use everglass_core::{Located, Mods};

/// Where something is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// On it.
    On,
    /// On the upper half: in a list, before it.
    Above,
    /// On its lower half.
    Below,
}

/// One thing done to an app. Written as a line of text, so a session can be kept and played again.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Presses an element: `click #save`.
    Click(String),
    /// Presses a place so many pixels right and down from the upper left corner of an element: `click-at #page 120 40`.
    ClickAt(String, f64, f64),
    /// Replaces the text of a field: `fill #name = Ada`.
    Fill(String, String),
    /// Types where the keyboard is.
    Type(String),
    /// Presses a key, such as `primary+k`.
    Key(String),
    /// Scrolls what an element is in by so many pixels, down when positive.
    Scroll(String, f64),
    /// Scrolls a list to the row with this number, counted from 1.
    Row(String, usize),
    /// Lets the app's clock run for so many seconds.
    Wait(f64),
    /// Two fingers on it that move so many times apart, or together when under 1.
    Zoom(String, f64),
    /// Waits, in real time, until this can be seen: for what comes from work that goes on. Ten seconds at most.
    Until(String),
    /// Changes the situation: `set size 375x812, dark`.
    Set(String),
    /// Presses an element while keys are held: `shift-click #row`, `primary-click #row`.
    ClickWith(Mods, String),
    /// Opens the context menu of an element.
    RightClick(String),
    /// Presses an element with the middle mouse button.
    MiddleClick(String),
    /// Presses an element twice, one press close after the other.
    DoubleClick(String),
    /// Puts the pointer over an element.
    Hover(String),
    /// Puts the pointer so many pixels right and down from the upper left corner of an element.
    Point(String, f64, f64),
    /// By so many pixels right and down.
    Drag(String, f64, f64),
    /// Picks up an element and lets it go on another one, or on its upper or lower half.
    Carry(String, Place, String),
    /// Sets the number of a slider.
    Put(String, f64),
    /// Lets files go over an element.
    Drop(String, Vec<String>),
    /// Holds files over an element, without letting them go. None takes them away again.
    Over(Option<String>),
    /// Pastes files, as if they were copied in the system's file window.
    PasteFiles(Vec<String>),
    /// Pastes the picture in this file, as if it was copied in another app.
    PastePicture(String),
    /// Lets the app hear a WAV file where it listens with this key.
    Hear(String, String),
    /// Presses the latest notification with this title.
    Notification(String),
    /// Answers the app's question where the user is: `locate 52.52 13.4`, `locate refused` or `locate failed`.
    Locate(Located),
    /// Answers the app's question for files; none cancels.
    Files(Vec<String>),
    /// Chooses from the menu bar: `File > Save`.
    Choose(String),
    /// Presses keys while another app is in front.
    Global(String),
    /// Starts the app again with these words, such as a link or a file.
    Open(Vec<String>),
    /// Goes to another window of the app: its key, or `main`.
    Window(String),
    /// Closes the window in front.
    Close,
    /// Quits, as with the system's menu or keys.
    Quit,
    /// Chooses from the menu of the tray icon: `tray Settings…`.
    Tray(String),
    /// Brings the first window back after the app hid it, as a click on its icon in the Dock does.
    Show,
    /// Presses Alt by itself, which shows a menu bar that waits.
    Alt,
}

/// `#a above #b`, where the words between are not in quotes.
fn carry(s: &str) -> Option<Step> {
    let words = [(" to ", Place::On), (" above ", Place::Above), (" below ", Place::Below)];
    let quoted = |at: usize| s[..at].matches('"').count() % 2 == 1;
    let (at, word, place) =
        words.iter().flat_map(|(w, p)| s.match_indices(w).map(move |(at, _)| (at, *w, *p))).find(|(at, ..)| !quoted(*at))?;
    Some(Step::Carry(s[..at].trim().into(), place, s[at + word.len()..].trim().into()))
}

/// The key that shortcuts are pressed with on this system.
fn primary() -> Mods {
    let apple = cfg!(any(target_os = "macos", target_os = "ios"));
    Mods { meta: apple, ctrl: !apple, ..Mods::default() }
}

fn paths(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|p| !p.is_empty()).map(Into::into).collect()
}

impl Step {
    /// Reads `click button "Save"`, `shift-click #row`, `primary-click #row`, `fill #name = Ada`, `type hello`, `key primary+k`, `scroll #list 300`, `row #list 300`, `wait 0.5`, `until "Ready"`, `zoom #map 1.5`,
    /// `set size 375x812, dark`, `right-click #file`, `hover #save`, `point #chart 120 40`, `click-at #page 120 40`, `drag #handle 40 0`, `carry #card to #done`, `carry #row above #other`, `put #volume = 30`,
    /// `drop #photos = a.png, b.png`, `over #photos`, `paste-files a.png`, `paste-picture a.png`, `hear voice = a.wav`, `locate 52.52 13.4`,
    /// `files a.png`,
    /// `choose File > Save`, `tray Settings…`, `window settings`, `show`, `alt`, `close` or `quit`.
    pub fn parse(line: &str) -> Result<Step, String> {
        let line = line.trim();
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let bad = |why: &str| Err(format!("Can't read the step {line:?}: {why}."));
        match verb {
            "close" => return Ok(Step::Close),
            "quit" => return Ok(Step::Quit),
            "show" => return Ok(Step::Show),
            "alt" => return Ok(Step::Alt),
            "files" => return Ok(Step::Files(paths(rest))),
            "open" => return Ok(Step::Open(paths(rest))),
            "over" => return Ok(Step::Over((!rest.is_empty()).then(|| rest.into()))),
            _ => {}
        }
        if rest.is_empty() {
            return bad("it is a verb and what to do it to, like click #save");
        }
        Ok(match verb {
            "click" => Step::Click(rest.into()),
            "shift-click" => Step::ClickWith(Mods { shift: true, ..Mods::default() }, rest.into()),
            "primary-click" => Step::ClickWith(primary(), rest.into()),
            "fill" => match rest.split_once('=') {
                Some((s, t)) => Step::Fill(s.trim().into(), t.trim().replace("\\n", "\n")),
                None => return bad("write fill #field = text"),
            },
            "type" => Step::Type(rest.replace("\\n", "\n")),
            "key" => Step::Key(rest.into()),
            "scroll" => match rest.rsplit_once(' ').and_then(|(s, by)| Some((s, by.parse().ok()?))) {
                Some((s, by)) => Step::Scroll(s.into(), by),
                None => return bad("write scroll #list 300"),
            },
            "row" => match rest.rsplit_once(' ').and_then(|(s, n)| Some((s, n.parse().ok().filter(|n| *n > 0)?))) {
                Some((s, n)) => Step::Row(s.into(), n),
                None => return bad("write row #list 300"),
            },
            "wait" => match rest.parse::<f64>() {
                Ok(s) if (0.0..=3600.0).contains(&s) => Step::Wait(s),
                _ => return bad("write wait 0.5, in seconds"),
            },
            "zoom" => match rest.rsplit_once(' ').and_then(|(s, by)| Some((s, by.parse().ok().filter(|b| *b > 0.0)?))) {
                Some((s, by)) => Step::Zoom(s.trim().into(), by),
                None => return bad("write zoom #map 1.5"),
            },
            "until" => Step::Until(rest.into()),
            "set" => Step::Set(rest.into()),
            "right-click" => Step::RightClick(rest.into()),
            "middle-click" => Step::MiddleClick(rest.into()),
            "double-click" => Step::DoubleClick(rest.into()),
            "hover" => Step::Hover(rest.into()),
            "drag" => {
                let mut parts = rest.rsplitn(3, ' ');
                let (y, x, s) = (parts.next(), parts.next(), parts.next());
                match (s, x.and_then(|x| x.parse().ok()), y.and_then(|y| y.parse().ok())) {
                    (Some(s), Some(x), Some(y)) => Step::Drag(s.trim().into(), x, y),
                    _ => return bad("write drag #handle 40 0, in pixels right and down"),
                }
            }
            "click-at" => {
                let mut parts = rest.rsplitn(3, ' ');
                let (y, x, s) = (parts.next(), parts.next(), parts.next());
                match (s, x.and_then(|x| x.parse().ok()), y.and_then(|y| y.parse().ok())) {
                    (Some(s), Some(x), Some(y)) => Step::ClickAt(s.trim().into(), x, y),
                    _ => return bad("write click-at #page 120 40, in pixels right and down from its upper left corner"),
                }
            }
            "point" => {
                let mut parts = rest.rsplitn(3, ' ');
                let (y, x, s) = (parts.next(), parts.next(), parts.next());
                match (s, x.and_then(|x| x.parse().ok()), y.and_then(|y| y.parse().ok())) {
                    (Some(s), Some(x), Some(y)) => Step::Point(s.trim().into(), x, y),
                    _ => return bad("write point #chart 120 40, in pixels right and down from its upper left corner"),
                }
            }
            "carry" => match carry(rest) {
                Some(step) => step,
                None => return bad("write carry #card to #done, or above or below it"),
            },
            "put" => match rest.rsplit_once('=').and_then(|(s, v)| Some((s, v.trim().parse().ok()?))) {
                Some((s, v)) => Step::Put(s.trim().into(), v),
                None => return bad("write put #volume = 30"),
            },
            "drop" => match rest.split_once('=') {
                Some((s, f)) if !paths(f).is_empty() => Step::Drop(s.trim().into(), paths(f)),
                _ => return bad("write drop #photos = a.png, b.png"),
            },
            "paste-files" => Step::PasteFiles(paths(rest)),
            "paste-picture" => Step::PastePicture(rest.into()),
            "hear" => match rest.split_once('=') {
                Some((key, file)) => Step::Hear(key.trim().into(), file.trim().into()),
                None => return bad("write hear voice = hello.wav, with the key the app listens with"),
            },
            "notification" => Step::Notification(rest.into()),
            "locate" => match (rest, rest.split_once(' ').map(|(a, b)| (a.trim().parse::<f64>(), b.trim().parse::<f64>()))) {
                ("refused", _) => Step::Locate(Located::Refused),
                ("failed", _) => Step::Locate(Located::Failed("There is no answer".into())),
                (_, Some((Ok(latitude), Ok(longitude)))) if latitude.abs() <= 90.0 && longitude.abs() <= 180.0 => {
                    Step::Locate(Located::Found { latitude, longitude })
                }
                _ => return bad("write locate 52.52 13.4, locate refused or locate failed"),
            },
            "choose" => Step::Choose(rest.into()),
            "tray" => Step::Tray(rest.into()),
            "global" => Step::Global(rest.into()),
            "window" => Step::Window(rest.into()),
            _ => {
                return bad(
                    "the verbs are click, click-at, shift-click, primary-click, right-click, middle-click, double-click, hover, point, drag, carry, fill, type, key, scroll, zoom, row, put, over, drop, paste-files, paste-picture, hear, locate, files, choose, tray, global, open, window, show, alt, close, quit, wait, until and set",
                );
            }
        })
    }

    pub(crate) fn as_rust(&self) -> String {
        match self {
            Step::Click(s) => format!("s.click({s:?}).unwrap()"),
            Step::Fill(s, t) => format!("s.fill({s:?}, {t:?}).unwrap()"),
            Step::Type(t) => format!("s.type_text({t:?}).unwrap()"),
            Step::Key(k) => format!("s.key({k:?}).unwrap()"),
            Step::Scroll(s, by) => format!("s.scroll({s:?}, {by:?}).unwrap()"),
            Step::Wait(t) => format!("s.wait({t:?})"),
            Step::Set(w) => format!("s.set({w:?}).unwrap()"),
            other => format!("s.step({:?}).unwrap()", other.to_string()),
        }
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Click(s) => write!(f, "click {s}"),
            Step::Fill(s, t) => write!(f, "fill {s} = {}", t.replace('\n', "\\n")),
            Step::Type(t) => write!(f, "type {}", t.replace('\n', "\\n")),
            Step::Key(k) => write!(f, "key {k}"),
            Step::Scroll(s, by) => write!(f, "scroll {s} {by}"),
            Step::Row(s, n) => write!(f, "row {s} {n}"),
            Step::Wait(t) => write!(f, "wait {t}"),
            Step::Zoom(s, by) => write!(f, "zoom {s} {by}"),
            Step::Until(s) => write!(f, "until {s}"),
            Step::Set(w) => write!(f, "set {w}"),
            Step::ClickWith(m, s) => write!(f, "{}-click {s}", if m.shift { "shift" } else { "primary" }),
            Step::RightClick(s) => write!(f, "right-click {s}"),
            Step::MiddleClick(s) => write!(f, "middle-click {s}"),
            Step::DoubleClick(s) => write!(f, "double-click {s}"),
            Step::Hover(s) => write!(f, "hover {s}"),
            Step::ClickAt(s, x, y) => write!(f, "click-at {s} {x} {y}"),
            Step::Point(s, x, y) => write!(f, "point {s} {x} {y}"),
            Step::Drag(s, x, y) => write!(f, "drag {s} {x} {y}"),
            Step::Carry(s, place, to) => {
                let word = match place {
                    Place::On => "to",
                    Place::Above => "above",
                    Place::Below => "below",
                };
                write!(f, "carry {s} {word} {to}")
            }
            Step::Put(s, v) => write!(f, "put {s} = {v}"),
            Step::Drop(s, p) => write!(f, "drop {s} = {}", p.join(", ")),
            Step::Over(s) => write!(f, "over {}", s.as_deref().unwrap_or_default()),
            Step::PasteFiles(p) => write!(f, "paste-files {}", p.join(", ")),
            Step::PastePicture(p) => write!(f, "paste-picture {p}"),
            Step::Hear(k, p) => write!(f, "hear {k} = {p}"),
            Step::Locate(Located::Found { latitude, longitude }) => write!(f, "locate {latitude} {longitude}"),
            Step::Notification(title) => write!(f, "notification {title}"),
            Step::Locate(Located::Refused) => write!(f, "locate refused"),
            Step::Locate(Located::Failed(_)) => write!(f, "locate failed"),
            Step::Files(p) => write!(f, "files {}", p.join(", ")),
            Step::Choose(p) => write!(f, "choose {p}"),
            Step::Global(k) => write!(f, "global {k}"),
            Step::Open(w) => write!(f, "open {}", w.join(", ")),
            Step::Window(k) => write!(f, "window {k}"),
            Step::Close => write!(f, "close"),
            Step::Quit => write!(f, "quit"),
            Step::Show => write!(f, "show"),
            Step::Alt => write!(f, "alt"),
            Step::Tray(p) => write!(f, "tray {p}"),
        }
    }
}
