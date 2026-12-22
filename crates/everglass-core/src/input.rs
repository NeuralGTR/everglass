use kurbo::{Point, Vec2};

use crate::image::Image;

/// Something the user (or an agent, or a test) did.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Move(Point),
    /// The pointer left the window.
    Leave,
    /// The main button or a finger went down. `clicks` is 1, 2 (a word) or 3 (a line).
    Down {
        at: Point,
        clicks: u8,
        shift: bool,
    },
    Up(Point),
    /// Two fingers moved apart (over 1) or together around a place.
    Zoom {
        at: Point,
        by: f64,
    },
    /// The other mouse button, or a long press.
    Context(Point),
    /// Files are held over the window. Without a place the system didn't say where.
    Over(Option<Point>),
    /// They were taken away again.
    OverEnd,
    /// Files were let go over the window.
    Drop {
        at: Option<Point>,
        files: Vec<std::path::PathBuf>,
    },
    Wheel {
        at: Point,
        by: Vec2,
        unit: WheelUnit,
    },
    Key {
        key: Key,
        mods: Mods,
    },
    /// One of [`App::global_keys`](crate::App::global_keys), as the app writes it.
    Global(String),
    /// Another copy of the app was started with these words.
    Opened(Vec<String>),
    /// Finished text: typed, dictated, or committed by an input method.
    Text(String),
    /// Text an input method is still composing, shown at the caret; empty when it stops.
    Preedit(String),
    /// The clipboard's text, handed over after the app asked to paste.
    Paste(String),
    /// The clipboard's files or picture, for an element with [`El::on_paste`](crate::El::on_paste).
    PasteThing(Pasted),
}

/// What was pasted, when it isn't text.
#[derive(Clone, Debug, PartialEq)]
pub enum Pasted {
    /// Copied in the system's file window.
    Files(Vec<std::path::PathBuf>),
    /// Copied from another app, or a picture of the screen.
    Picture(Image),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelUnit {
    Lines,
    Pixels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that makes a character, lower-case and without its modifiers.
    Char(char),
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    /// F1 is `F(1)`.
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Mods {
    /// Command on Apple systems, Control everywhere else.
    pub fn primary(self) -> bool {
        if cfg!(any(target_os = "macos", target_os = "ios")) { self.meta } else { self.ctrl }
    }
    /// The modifier that moves by whole words: Option on Apple systems, Control elsewhere.
    pub fn word(self) -> bool {
        if cfg!(any(target_os = "macos", target_os = "ios")) { self.alt } else { self.ctrl }
    }
}

impl Key {
    /// Reads `primary+shift+k`, `enter`, `ctrl+left`; `primary` is Command or Control, as the system has it.
    pub fn parse(s: &str) -> Option<(Key, Mods)> {
        let mut mods = Mods::default();
        let mut parts = s.split('+').map(str::trim).collect::<Vec<_>>();
        // "+" itself, alone or after modifiers.
        let last = if s.ends_with('+') { "+" } else { parts.pop()? };
        for p in parts.into_iter().filter(|p| !p.is_empty()) {
            match p.to_ascii_lowercase().as_str() {
                "shift" => mods.shift = true,
                "ctrl" | "control" => mods.ctrl = true,
                "alt" | "option" => mods.alt = true,
                "meta" | "cmd" | "command" | "super" => mods.meta = true,
                "primary" if cfg!(any(target_os = "macos", target_os = "ios")) => mods.meta = true,
                "primary" => mods.ctrl = true,
                _ => return None,
            }
        }
        let key = match last.to_ascii_lowercase().as_str() {
            "enter" | "return" => Key::Enter,
            "tab" => Key::Tab,
            "escape" | "esc" => Key::Escape,
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "insert" => Key::Insert,
            "space" => Key::Char(' '),
            f if f.strip_prefix('f').and_then(|n| n.parse().ok()).is_some_and(|n: u8| (1..=24).contains(&n)) => {
                Key::F(f[1..].parse().ok()?)
            }
            other => {
                let mut c = other.chars();
                let key = Key::Char(c.next()?);
                if c.next().is_some() {
                    return None;
                }
                key
            }
        };
        Some((key, mods))
    }
}
