use std::io::Write;
use std::time::Instant;

use everglass_core::{Drive, Input, Key, Mods, NodeInfo, Pasted, Point};

use crate::{Place, Step, selector};

/// Writes down what a person does in a window, as steps that [`Session::replay`](crate::Session::replay) does again.
///
/// Names of things on the screen end up in the file, as steps say what was pressed. What is typed in a field marked
/// [`secret`](everglass_core::El::secret) does not.
pub struct Recorder {
    out: Box<dyn Write>,
    window: String,
    last: Option<Instant>,
    down: Option<(Point, NodeInfo, String)>,
    /// What was held then.
    mods: Mods,
    /// A step that may still grow: typing, or scrolling.
    /// The second of two presses is down.
    twice: bool,
    open: Option<Step>,
}

impl Recorder {
    /// Goes on with a recording: the app is where the steps in it lead.
    pub fn new(out: impl Write + 'static) -> Self {
        Self { out: Box::new(out), window: String::new(), last: None, down: None, mods: Mods::default(), twice: false, open: None }
    }

    /// Sees an input before the app does.
    pub fn saw(&mut self, app: &mut dyn Drive, input: &Input) -> std::io::Result<()> {
        let nodes = app.nodes();
        if app.env().window != self.window {
            self.window.clone_from(&app.env().window);
            let key = if self.window.is_empty() { "main".into() } else { self.window.clone() };
            self.write(Step::Window(key))?;
        }
        let user = |app: &mut dyn Drive, at: Point| {
            let under = app.under(at);
            let found: Vec<&NodeInfo> = under.iter().filter_map(|u| nodes.iter().find(|n| n.id == *u)).collect();
            found.iter().find(|n| n.pressable || n.takes_text || n.double || n.range.is_some()).or(found.first()).map(|n| (*n).clone())
        };
        let field = nodes.iter().find(|n| n.focused && n.takes_text);
        match input {
            Input::Alt => self.write(Step::Alt)?,
            Input::Down { at, mods, clicks } => {
                self.twice = *clicks == 2;
                self.mods = *mods;
                self.down = user(app, *at).map(|n| {
                    let s = selector(&nodes, &n);
                    (*at, n, s)
                });
            }
            Input::Up(at) => {
                let Some((from, n, s)) = self.down.take() else { return Ok(()) };
                let by = *at - from;
                if let Some((id, over)) = app.carrying() {
                    let find = |id: u64| nodes.iter().find(|n| n.id == id);
                    if let (Some(n), Some(to)) = (find(id), over.and_then(find)) {
                        // Between rows the half matters.
                        let place = match () {
                            () if !to.carries => Place::On,
                            () if at.y < to.rect.center().y => Place::Above,
                            () => Place::Below,
                        };
                        self.write(Step::Carry(selector(&nodes, n), place, selector(&nodes, to)))?;
                    }
                    return Ok(());
                }
                if n.live && by.hypot() <= 4.0 && !(self.mods.shift || self.mods.primary()) {
                    let at = from - n.rect.origin();
                    self.write(Step::ClickAt(s, at.x.round(), at.y.round()))?;
                } else if by.hypot() > 4.0 {
                    self.write(Step::Drag(s, by.x.round(), by.y.round()))?;
                } else if n.double && self.twice {
                    // The first of the two waits here, and is a part of this.
                    self.open = None;
                    self.write(Step::DoubleClick(s))?;
                } else if n.double && !(self.mods.shift || self.mods.primary()) {
                    self.flush()?;
                    self.open = Some(Step::Click(s));
                } else if n.pressable || n.takes_text {
                    let held = self.mods.shift || self.mods.primary();
                    self.write(if held { Step::ClickWith(self.mods, s) } else { Step::Click(s) })?;
                }
            }
            Input::Context(at) => {
                if let Some(n) = user(app, *at) {
                    self.write(Step::RightClick(selector(&nodes, &n)))?;
                }
            }
            Input::Middle { at, down: true } => {
                if let Some(n) = user(app, *at) {
                    self.write(Step::MiddleClick(selector(&nodes, &n)))?;
                }
            }
            Input::Text(t) | Input::Paste(t) => {
                if field.is_some_and(|f| f.value.as_deref() == Some("[secret]")) {
                    if self.open.take().is_some() || self.down.is_none() {
                        self.note("something secret was typed here")?;
                    }
                } else if let Some(Step::Type(so_far)) = &mut self.open {
                    so_far.push_str(t);
                } else {
                    self.flush()?;
                    self.open = Some(Step::Type(t.clone()));
                }
            }
            Input::Global(keys) => self.write(Step::Global(keys.clone()))?,
            Input::Opened(words) => self.write(Step::Open(words.clone()))?,
            // What it writes comes after it.
            Input::Key { key: Key::Char(_), mods } if field.is_some_and(|f| f.live) && !(mods.ctrl || mods.alt || mods.meta) => {}
            Input::Key { key, mods } => self.write(Step::Key(keys(key, *mods)))?,
            Input::Wheel { at, by, .. } => {
                let nodes_under = app.under(*at);
                let Some(n) = nodes_under.iter().filter_map(|u| nodes.iter().find(|n| n.id == *u)).find(|n| n.scroll.is_some() || n.live)
                else {
                    return Ok(());
                };
                let s = selector(&nodes, n);
                match &mut self.open {
                    Some(Step::Scroll(to, so_far)) if *to == s => *so_far += by.y,
                    _ => {
                        self.flush()?;
                        self.open = Some(Step::Scroll(s, by.y));
                    }
                }
            }
            Input::Zoom { at, by } => {
                let Some(n) = app.under(*at).first().and_then(|u| nodes.iter().find(|n| n.id == *u)) else { return Ok(()) };
                let s = selector(&nodes, n);
                match &mut self.open {
                    Some(Step::Zoom(to, so_far)) if *to == s => *so_far *= by,
                    _ => {
                        self.flush()?;
                        self.open = Some(Step::Zoom(s, *by));
                    }
                }
            }
            Input::Drop { at, files } => {
                if let Some(n) = at.and_then(|at| user(app, at)) {
                    let files = files.iter().map(|f| f.display().to_string()).collect();
                    self.write(Step::Drop(selector(&nodes, &n), files))?;
                }
            }
            Input::PasteThing(Pasted::Files(files)) => {
                self.write(Step::PasteFiles(files.iter().map(|f| f.display().to_string()).collect()))?;
            }
            // Its pixels aren't in a file that a step could name.
            Input::PasteThing(Pasted::Picture(_)) => self.note("a picture was pasted here")?,
            Input::ContextUp(_) | Input::KeyPlace(_) | Input::Side { .. } | Input::KeyUp { .. } | Input::Held(_) | Input::Front(_) => {}
            Input::Over(_) | Input::OverEnd | Input::Move(_) | Input::Leave | Input::Preedit { .. } | Input::Middle { .. } => {}
        }
        Ok(())
    }

    fn write(&mut self, step: Step) -> std::io::Result<()> {
        self.flush()?;
        // What the app does by itself in the meantime has to happen again too.
        let now = Instant::now();
        let waited = self.last.replace(now).map_or(0.0, |l| (now - l).as_secs_f64());
        if waited > 0.3 {
            writeln!(self.out, "wait {waited:.1}")?;
        }
        writeln!(self.out, "{step}")?;
        self.out.flush()
    }

    fn note(&mut self, words: &str) -> std::io::Result<()> {
        writeln!(self.out, "// {words}")?;
        self.out.flush()
    }

    /// Writes a step that could still have grown.
    pub fn flush(&mut self) -> std::io::Result<()> {
        match self.open.take() {
            Some(step) => {
                writeln!(self.out, "{step}")?;
                self.out.flush()
            }
            None => Ok(()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // There is no one left to tell.
        let _ = self.flush();
    }
}

fn keys(key: &Key, mods: Mods) -> String {
    let mut out = String::new();
    for (on, name) in [(mods.primary(), "primary+"), (mods.shift, "shift+"), (mods.alt, "alt+")] {
        if on {
            out.push_str(name);
        }
    }
    if mods.ctrl && cfg!(target_os = "macos") {
        out.push_str("ctrl+");
    }
    match key {
        Key::Char(' ') => out.push_str("space"),
        Key::Char(c) => out.push(*c),
        Key::F(n) => out.push_str(&format!("f{n}")),
        other => out.push_str(&format!("{other:?}").to_lowercase()),
    }
    out
}
