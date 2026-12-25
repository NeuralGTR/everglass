use kurbo::{Point, Vec2};

use crate::image::Image;

/// Something the user (or an agent, or a test) did.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The pointer moved here.
    Move(Point),
    /// The pointer left the window.
    Leave,
    /// Alt was pressed and let go by itself, which shows a menu bar that waits.
    Alt,
    /// The main button or a finger went down. `clicks` is 1, 2 (a word) or 3 (a line).
    Down {
        /// Where it is.
        at: Point,
        /// How many times in a row: 2 for a double click.
        clicks: u8,
        /// What was held on the keyboard.
        mods: Mods,
    },
    /// The pointer was let go here.
    Up(Point),
    /// Two fingers moved apart (over 1) or together around a place.
    Zoom {
        /// Between the two fingers.
        at: Point,
        /// How many times further apart they are than at the last one.
        by: f64,
    },
    /// The other mouse button, or a long press.
    Context(Point),
    /// The other mouse button was let go here.
    ContextUp(Point),
    /// The middle mouse button, usually the wheel, went down here, or was let go.
    Middle {
        /// Where it is.
        at: Point,
        /// Whether it went down.
        down: bool,
    },
    /// The mouse button that goes back or forward, usually at the side, went down here, or was let go.
    Side {
        /// Where it is.
        at: Point,
        /// The one that goes forward.
        forward: bool,
        /// Whether it went down.
        down: bool,
    },
    /// Files are held over the window. Without a place the system didn't say where.
    Over(Option<Point>),
    /// They were taken away again.
    OverEnd,
    /// Files were let go over the window.
    Drop {
        /// Where they were let go. None when the system doesn't say.
        at: Option<Point>,
        /// The files.
        files: Vec<std::path::PathBuf>,
    },
    /// The wheel or two fingers on a trackpad.
    Wheel {
        /// Where the pointer is.
        at: Point,
        /// How far, down and to the right.
        by: Vec2,
        /// What it is counted in.
        unit: WheelUnit,
    },
    /// A key went down.
    Key {
        /// The key.
        key: Key,
        /// What was held with it.
        mods: Mods,
    },
    /// Where the key is that goes down next. Comes before [`Key`](Self::Key), when the system says it.
    KeyPlace(KeyPlace),
    /// A key was let go.
    KeyUp {
        /// The key.
        key: Key,
        /// What was held with it.
        mods: Mods,
    },
    /// What is held on the keyboard changed.
    Held(Mods),
    /// The window got the keyboard, or lost it to another one.
    Front(bool),
    /// One of [`App::global_keys`](crate::App::global_keys), as the app writes it.
    Global(String),
    /// Another copy of the app was started with these words.
    Opened(Vec<String>),
    /// Finished text: typed, dictated, or committed by an input method.
    Text(String),
    /// Text an input method is still composing, shown at the caret; empty when it stops.
    Preedit {
        /// The text.
        text: String,
        /// What is selected in it, or where its caret is, in bytes. None when the system doesn't say.
        selected: Option<(usize, usize)>,
    },
    /// The clipboard's text, handed over after the app asked to paste.
    Paste(String),
    /// The clipboard's files or picture, for an element with [`El::on_paste`](crate::El::on_paste).
    PasteThing(Pasted),
}

/// Which key of the keyboard it is, whatever it writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyPlace {
    /// As browsers name it in `KeyboardEvent.code`: `KeyA` is where A is on an American keyboard. Empty when no one knows.
    pub code: String,
    /// Whether it is on the block of numbers at the side.
    pub keypad: bool,
}

/// What was pasted, when it isn't text.
#[derive(Clone, Debug, PartialEq)]
pub enum Pasted {
    /// Copied in the system's file window.
    Files(Vec<std::path::PathBuf>),
    /// Copied from another app, or a picture of the screen.
    Picture(Image),
}

/// What a wheel counts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelUnit {
    /// Lines of text, for a wheel with notches.
    Lines,
    /// Pixels, for a trackpad.
    Pixels,
}

/// A key of the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that makes a character, lower-case and without its modifiers.
    Char(char),
    /// Enter, also called Return.
    Enter,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Backspace, which takes the letter before the caret.
    Backspace,
    /// Delete, which takes the letter after the caret.
    Delete,
    /// The arrow to the left.
    Left,
    /// The arrow to the right.
    Right,
    /// The arrow up.
    Up,
    /// The arrow down.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Insert.
    Insert,
    /// F1 is `F(1)`.
    F(u8),
}

/// What is held while a key is pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt, or Option on a Mac.
    pub alt: bool,
    /// Command on a Mac, the Windows key elsewhere.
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
    /// Where this key is on an American keyboard, for one that no real keyboard pressed.
    pub(crate) fn usual_place(&self) -> KeyPlace {
        let code = match self {
            Key::Char(c) if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
            Key::Char(c) if c.is_ascii_digit() => format!("Digit{c}"),
            Key::Char(c) => match c {
                ' ' => "Space",
                '-' => "Minus",
                '=' => "Equal",
                '[' => "BracketLeft",
                ']' => "BracketRight",
                '\\' => "Backslash",
                ';' => "Semicolon",
                '\'' => "Quote",
                '`' => "Backquote",
                ',' => "Comma",
                '.' => "Period",
                '/' => "Slash",
                _ => "",
            }
            .into(),
            Key::Left | Key::Right | Key::Up | Key::Down => format!("Arrow{self:?}"),
            Key::F(n) => format!("F{n}"),
            k => format!("{k:?}"),
        };
        KeyPlace { code, keypad: false }
    }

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
