use kurbo::{Point, Vec2};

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
    /// The other mouse button, or a long press.
    Context(Point),
    /// Files were let go over the window.
    Drop {
        at: Point,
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
    /// Finished text: typed, dictated, or committed by an input method.
    Text(String),
    /// Text an input method is still composing, shown at the caret; empty when it stops.
    Preedit(String),
    /// The clipboard's text, handed over after the app asked to paste.
    Paste(String),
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
            "space" => Key::Char(' '),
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
