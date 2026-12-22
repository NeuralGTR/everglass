//! Lets AI agents and tests use an Everglass app without a screen.
//!
//! A [`Session`] uses the app the way a person would: it finds things by what they are called, presses them where they
//! are, and is told when something is in the way. [`serve`] offers the same to any AI agent that speaks the Model
//! Context Protocol.

mod mcp;
mod step;

use std::time::{Duration, Instant};

use everglass_core::{Change, Drive, Env, Finding, Input, Key, NodeInfo, PaintMode, Point, Role, Size, Theme, Vec2, WheelUnit};
pub use everglass_paint::Picture;
pub use mcp::serve;
pub use step::Step;

/// An app in the hands of an agent or a test. Its clock only moves when it is told to.
pub struct Session {
    app: Box<dyn Drive>,
    seen: Vec<NodeInfo>,
    steps: Vec<Step>,
    copied: String,
    opened: Vec<String>,
}

/// One problem, and every situation it shows up in.
#[derive(Clone, Debug)]
pub struct Everywhere {
    pub finding: Finding,
    pub situations: Vec<String>,
}

const FRAME: f64 = 1.0 / 60.0;

impl Session {
    pub fn new(app: impl Drive + 'static) -> Self {
        let mut s = Self { app: Box::new(app), seen: Vec::new(), steps: Vec::new(), copied: String::new(), opened: Vec::new() };
        s.settle();
        s.seen = s.app.nodes();
        s
    }

    pub fn app(&mut self) -> &mut dyn Drive {
        &mut *self.app
    }

    /// Everything on screen, now.
    pub fn nodes(&mut self) -> Vec<NodeInfo> {
        self.app.nodes()
    }

    /// The text last copied by the app.
    pub fn copied(&self) -> &str {
        &self.copied
    }

    /// Web addresses the app asked to open. Nothing is really opened.
    pub fn opened(&self) -> &[String] {
        &self.opened
    }

    fn effects(&mut self) {
        if let Some(t) = self.app.take_copied() {
            self.copied = t;
        }
        self.opened.extend(self.app.take_opened());
        if self.app.take_paste_request() {
            self.app.handle(Input::Paste(self.copied.clone()));
        }
    }

    /// Waits until nothing moves and background work is back, for at most ten seconds of each.
    pub fn settle(&mut self) {
        let start = Instant::now();
        let until = self.app.now() + 10.0;
        loop {
            self.effects();
            let news = self.app.poll();
            if self.app.animating() && self.app.now() < until {
                let next = self.app.now() + FRAME;
                self.app.tick(next);
            } else if self.app.tasks() > 0 && start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(1));
            } else if !news {
                return;
            }
        }
    }

    /// Lets time pass: timers go off and springs move, frame by frame.
    pub fn wait(&mut self, seconds: f64) {
        let until = self.app.now() + seconds.max(0.0);
        while self.app.now() < until {
            let next = (self.app.now() + FRAME).min(until);
            self.app.tick(next);
            self.app.poll();
            self.effects();
        }
    }

    /// Finds one element.
    ///
    /// `@k3f9ab` is a reference from a snapshot, `#save` a key, `"Save"` a name, `button "Save"` a role and a name, and
    /// `button` a role alone. A name may be a part of the whole one when only one element has it.
    pub fn find(&mut self, selector: &str) -> Result<NodeInfo, String> {
        let nodes = self.app.nodes();
        let s = selector.trim();
        let (kind, name) = match s.split_once('"') {
            Some((kind, rest)) => (kind.trim(), Some(rest.strip_suffix('"').unwrap_or(rest))),
            None => (s, None),
        };
        let test = |n: &&NodeInfo| {
            if let Some(key) = kind.strip_prefix('#') {
                n.key.as_deref() == Some(key)
            } else if kind.starts_with('@') {
                n.reference() == kind
            } else {
                kind.is_empty() || role(n) == kind
            }
        };
        let of_kind: Vec<&NodeInfo> = nodes.iter().filter(test).collect();
        let mut found: Vec<&NodeInfo> = match name {
            None => of_kind,
            Some(name) => {
                let exact: Vec<_> = of_kind.iter().filter(|n| n.name == name).copied().collect();
                let part = || of_kind.iter().filter(|n| n.name.to_lowercase().contains(&name.to_lowercase())).copied().collect();
                if exact.is_empty() { part() } else { exact }
            }
        };
        // The words in a button are found as the button.
        if found.len() > 1 && kind.is_empty() {
            let all = found.clone();
            found.retain(|n| !all.iter().any(|b| b.pressable && within(&nodes, n, b.id)));
        }
        match found.as_slice() {
            [one] => Ok((*one).clone()),
            [] => {
                let mut near: Vec<String> = nodes.iter().filter(|n| n.pressable || n.value.is_some()).map(|n| format!("  {n}")).collect();
                near.truncate(20);
                Err(format!("Nothing matches {s}. What can be used:\n{}", near.join("\n")))
            }
            many => {
                let list: Vec<String> = many.iter().take(10).map(|n| format!("  {n}")).collect();
                Err(format!("{} elements match {s}. Use one of these references:\n{}", many.len(), list.join("\n")))
            }
        }
    }

    /// Brings an element into sight and gives a point a press on it would reach.
    fn reach(&mut self, selector: &str) -> Result<(NodeInfo, Point), String> {
        let id = self.find(selector)?.id;
        self.app.reveal(id);
        self.settle();
        let nodes = self.app.nodes();
        let n = nodes.iter().find(|n| n.id == id).ok_or("It went away while it was brought into sight.")?.clone();
        if n.visible.area() <= 0.0 {
            return Err(format!("{n} can't be seen, and scrolling doesn't bring it into sight."));
        }
        let v = n.visible;
        let spots = [(0.5, 0.5), (0.1, 0.5), (0.9, 0.5), (0.5, 0.1), (0.5, 0.9)];
        for (x, y) in spots {
            let at = Point::new(v.x0 + v.width() * x, v.y0 + v.height() * y);
            // A press on something inside it counts, unless that takes the press for itself.
            let under = self.app.under(at);
            let first = under.iter().find(|u| **u == id || nodes.iter().any(|k| k.id == **u && (k.pressable || k.value.is_some())));
            if first == Some(&id) || !n.pressable && under.contains(&id) {
                return Ok((n, at));
            }
        }
        let over = self.app.under(v.center());
        let over = over.first().and_then(|u| nodes.iter().find(|k| k.id == *u));
        Err(format!("{n} is covered by {}.", over.map_or("nothing that can be pressed".into(), ToString::to_string)))
    }

    fn press_at(&mut self, at: Point, clicks: u8) {
        self.app.handle(Input::Move(at));
        self.app.handle(Input::Down { at, clicks, shift: false });
        self.app.handle(Input::Up(at));
        self.settle();
    }

    pub fn click(&mut self, selector: &str) -> Result<(), String> {
        self.run(Step::Click(selector.into()))
    }
    /// Replaces the text of a field.
    pub fn fill(&mut self, selector: &str, text: &str) -> Result<(), String> {
        self.run(Step::Fill(selector.into(), text.into()))
    }
    /// Types where the keyboard is.
    pub fn type_text(&mut self, text: &str) -> Result<(), String> {
        self.run(Step::Type(text.into()))
    }
    /// Presses a key, such as `enter` or `primary+shift+k`.
    pub fn key(&mut self, key: &str) -> Result<(), String> {
        self.run(Step::Key(key.into()))
    }
    /// Scrolls the box an element is, or is in, down by so many pixels; up when negative.
    pub fn scroll(&mut self, selector: &str, by: f64) -> Result<(), String> {
        self.run(Step::Scroll(selector.into(), by))
    }
    /// Puts the app in a situation: `size 375x812`, `dark`, `touch`, `text 1.5`, `pseudo`, `rtl`, and `no dark`.
    pub fn set(&mut self, situation: &str) -> Result<(), String> {
        self.run(Step::Set(situation.into()))
    }

    /// Does a step, and remembers it when it worked.
    pub fn run(&mut self, step: Step) -> Result<(), String> {
        match &step {
            Step::Click(s) => {
                let (n, at) = self.reach(s)?;
                if n.disabled {
                    return Err(format!("{n} is disabled."));
                }
                self.press_at(at, 1);
            }
            Step::Fill(s, text) => {
                let (n, at) = self.reach(s)?;
                if n.value.is_none() || n.disabled {
                    return Err(format!("{n} can't be typed in."));
                }
                self.press_at(at, 1);
                self.stroke("primary+a")?;
                self.stroke("backspace")?;
                self.app.handle(Input::Text(text.clone()));
            }
            Step::Type(text) => {
                if !self.app.nodes().iter().any(|n| n.focused && n.value.is_some()) {
                    return Err("The keyboard isn't in a field. Click one first, or fill it.".into());
                }
                self.app.handle(Input::Text(text.clone()));
            }
            Step::Key(k) => self.stroke(k)?,
            Step::Scroll(s, by) => {
                let n = self.find(s)?;
                let nodes = self.app.nodes();
                let mut at = Some(&n);
                while at.is_some_and(|n| n.scroll.is_none()) {
                    at = at.and_then(|n| nodes.iter().find(|p| Some(p.id) == n.parent));
                }
                let target = at.ok_or_else(|| format!("{n} isn't in anything that scrolls."))?;
                self.app.handle(Input::Wheel { at: target.visible.center(), by: Vec2::new(0.0, *by), unit: WheelUnit::Pixels });
            }
            Step::Wait(s) => self.wait(*s),
            Step::Set(what) => {
                let env = situation(self.app.env(), what)?;
                self.app.set_env(env);
            }
        }
        if !matches!(step, Step::Wait(_)) {
            self.settle();
        }
        self.steps.push(step);
        Ok(())
    }

    fn stroke(&mut self, key: &str) -> Result<(), String> {
        let (key, mods) = Key::parse(key).ok_or_else(|| format!("{key} isn't a key. Write it like enter, a or primary+shift+k."))?;
        // As on a keyboard: a plain letter types, one with Command or Control doesn't.
        let types = !mods.ctrl && !mods.meta && !mods.alt;
        let in_field = self.app.nodes().iter().any(|n| n.focused && n.value.is_some());
        match key {
            Key::Char(c) if types && in_field => {
                let text = if mods.shift { c.to_uppercase().to_string() } else { c.to_string() };
                self.app.handle(Input::Text(text));
            }
            key => self.app.handle(Input::Key { key, mods }),
        }
        self.settle();
        Ok(())
    }

    /// The screen as text: what is on it, what it is called and where it is.
    pub fn look(&mut self) -> String {
        let nodes = self.app.nodes();
        let env = self.app.env();
        let mut out = format!("window {:.0}x{:.0}{}\n", env.size.width, env.size.height, if env.theme.dark { " dark" } else { "" });
        let mut depths: Vec<(u64, usize)> = Vec::new();
        for n in nodes.iter().skip(1) {
            let above = n.parent.and_then(|p| depths.iter().rev().find(|d| d.0 == p)).map_or(0, |d| d.1);
            // The words of something that is named by them, and boxes that only arrange, say nothing new.
            let named = n.role == Role::Label && nodes.iter().any(|b| b.pressable && within(&nodes, n, b.id));
            let quiet = n.role == Role::GenericContainer && n.key.is_none() && n.name.is_empty();
            if named || quiet {
                depths.push((n.id, above));
                continue;
            }
            out.push_str(&format!("{}{n}\n", "  ".repeat(above + 1)));
            depths.push((n.id, above + 1));
        }
        self.seen = nodes;
        out
    }

    /// What is different since the last [`look`](Self::look) or `changes`.
    pub fn changes(&mut self) -> Vec<Change> {
        let now = self.app.nodes();
        let changes = Change::between(&self.seen, &now);
        self.seen = now;
        changes
    }

    /// A picture of the app, with secrets covered.
    pub fn picture(&mut self) -> Picture {
        everglass_paint::picture(&mut *self.app, PaintMode::Shared)
    }

    pub fn png(&mut self) -> Vec<u8> {
        png(&self.picture())
    }

    /// Problems on the screen as it is.
    pub fn audit(&mut self) -> Vec<Finding> {
        self.app.audit()
    }

    /// Problems on this screen on a phone, a tablet and a computer, each also dark, with large text, translated, and
    /// written right to left. The app is then put back as it was.
    pub fn audit_everywhere(&mut self) -> Vec<Everywhere> {
        let was = self.app.env().clone();
        let mut out: Vec<Everywhere> = Vec::new();
        for (place, size, touch) in
            [("phone", (375.0, 812.0), true), ("tablet", (820.0, 1180.0), true), ("computer", (1280.0, 800.0), false)]
        {
            for how in ["", "dark", "text 1.5", "pseudo", "rtl"] {
                let plain = Env {
                    size: Size::new(size.0, size.1),
                    touch,
                    theme: Theme::light(),
                    text_scale: 1.0,
                    pseudo: false,
                    right_to_left: false,
                    ..was.clone()
                };
                let env = if how.is_empty() { plain } else { situation(&plain, how).expect("a situation from the list above") };
                self.app.set_env(env);
                let name = if how.is_empty() { place.to_owned() } else { format!("{place} {how}") };
                for finding in self.app.audit() {
                    match out.iter_mut().find(|e| e.finding.rule == finding.rule && e.finding.source == finding.source) {
                        Some(e) if e.situations.contains(&name) => {}
                        Some(e) => e.situations.push(name.clone()),
                        None => out.push(Everywhere { finding, situations: vec![name.clone()] }),
                    }
                }
            }
        }
        self.app.set_env(was);
        self.settle();
        out
    }

    /// What is at a point of the picture, from the front back, with the code that made it.
    pub fn at(&mut self, x: f64, y: f64) -> Vec<NodeInfo> {
        let under = self.app.under(Point::new(x, y));
        let nodes = self.app.nodes();
        under.iter().filter_map(|u| nodes.iter().find(|n| n.id == *u).cloned()).collect()
    }

    /// The steps that worked so far.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The steps so far as a test, to keep what was just tried by hand.
    pub fn as_test(&mut self, name: &str) -> String {
        let mut lines =
            vec!["#[test]".to_owned(), format!("fn {name}() {{"), "    let mut s = everglass::test(App::default());".to_owned()];
        lines.extend(self.steps.iter().map(|s| format!("    {};", s.as_rust())));
        // What can be seen at the end is what the test holds on to.
        for n in self.app.nodes().iter().filter(|n| n.value.as_ref().is_some_and(|v| !v.is_empty() && v != "[secret]")).take(5) {
            let who = n.key.as_ref().map_or_else(|| format!("{} {:?}", role(n), n.name), |k| format!("#{k}"));
            lines.push(format!(
                "    assert_eq!(s.find({who:?}).unwrap().value.as_deref(), Some({:?}));",
                n.value.clone().unwrap_or_default()
            ));
        }
        lines.push("}".into());
        lines.join("\n")
    }
}

/// `TextInput` as `text-input`, as snapshots write it.
fn role(n: &NodeInfo) -> String {
    n.to_string().split([' ', '"']).next().unwrap_or_default().to_owned()
}

fn within(nodes: &[NodeInfo], n: &NodeInfo, id: u64) -> bool {
    let mut at = n.parent;
    while let Some(p) = at {
        if p == id {
            return true;
        }
        at = nodes.iter().find(|n| n.id == p).and_then(|n| n.parent);
    }
    false
}

/// `env` changed by words such as `size 375x812, dark, no touch`.
pub fn situation(env: &Env, words: &str) -> Result<Env, String> {
    let mut env = env.clone();
    for word in words.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let (on, what) = word.strip_prefix("no ").map_or((true, word), |w| (false, w));
        let (what, value) = what.split_once(' ').unwrap_or((what, ""));
        let bad =
            || format!("{word} isn't a situation. Use size 375x812, scale 2, text 1.5, dark, touch, pseudo, rtl or still, or no dark.");
        match what {
            "size" => {
                let (w, h) = value.split_once('x').ok_or_else(bad)?;
                let side = |s: &str| s.trim().parse::<f64>().ok().filter(|v| (1.0..=8000.0).contains(v)).ok_or_else(bad);
                env.size = Size::new(side(w)?, side(h)?);
            }
            "scale" => env.scale = value.parse().ok().filter(|v| (0.25..=4.0).contains(v)).ok_or_else(bad)?,
            "text" => env.text_scale = value.parse().ok().filter(|v| (0.5..=4.0).contains(v)).ok_or_else(bad)?,
            "dark" => env.theme = if on { Theme::dark() } else { Theme::light() },
            "touch" => env.touch = on,
            "pseudo" => env.pseudo = on,
            "rtl" => env.right_to_left = on,
            "still" => env.reduced_motion = on,
            _ => return Err(bad()),
        }
    }
    Ok(env)
}

pub fn png(p: &Picture) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, p.width.into(), p.height.into());
    e.set_color(png::ColorType::Rgba);
    // Writing to memory with the size it was made with doesn't fail.
    e.write_header().and_then(|mut w| w.write_image_data(&p.rgba)).expect("a picture of the size it says");
    out
}
