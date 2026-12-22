use std::path::PathBuf;

/// A menu of the app's menu bar. On macOS it is the system's; elsewhere it is drawn at the top of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu<M> {
    /// Its name.
    pub title: String,
    /// What is in it.
    pub items: Vec<Item<M>>,
}

/// One line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Item<M> {
    /// Something to choose.
    Choice {
        /// What it is called.
        label: String,
        /// Like `primary+shift+s`. Pressing it chooses the item.
        keys: Option<String>,
        /// What choosing it sends.
        message: M,
        /// Whether it can be chosen now.
        enabled: bool,
        /// Whether it has a tick.
        checked: bool,
    },
    /// A line between groups.
    Line,
    /// A menu in the menu.
    More(Menu<M>),
}

impl<M> Menu<M> {
    /// An empty menu with this name.
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), items: Vec::new() }
    }
    /// Adds something to choose.
    pub fn item(mut self, i: Item<M>) -> Self {
        self.items.push(i);
        self
    }
    /// Adds a line between groups.
    pub fn line(self) -> Self {
        self.item(Item::Line)
    }
    /// Adds a menu in the menu.
    pub fn more(self, m: Menu<M>) -> Self {
        self.item(Item::More(m))
    }
}

impl<M> Item<M> {
    /// Something to choose, and what it sends.
    pub fn new(label: impl Into<String>, message: M) -> Self {
        Self::Choice { label: label.into(), keys: None, message, enabled: true, checked: false }
    }
    /// Its keys, such as `primary+s`. The menu bar listens for them.
    pub fn keys(mut self, k: impl Into<String>) -> Self {
        if let Self::Choice { keys, .. } = &mut self {
            *keys = Some(k.into());
        }
        self
    }
    /// Whether it can be chosen now.
    pub fn enabled(mut self, yes: bool) -> Self {
        if let Self::Choice { enabled, .. } = &mut self {
            *enabled = yes;
        }
        self
    }
    /// Whether it has a tick.
    pub fn checked(mut self, yes: bool) -> Self {
        if let Self::Choice { checked, .. } = &mut self {
            *checked = yes;
        }
        self
    }
}

/// An icon in the system's tray or menu bar, with a menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Tray<M> {
    /// The picture.
    pub icon: crate::Image,
    /// What it says when the pointer rests on it.
    pub tooltip: String,
    /// What opens when it is pressed.
    pub menu: Menu<M>,
}

/// A window: one an app has open besides its first one, or what the first one is like. The app says what there is, and
/// opening, closing and changing them follows from that.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// What the app knows it by, in [`Env::window`](crate::Env::window). Empty for the first one.
    pub key: String,
    /// Empty for the app's name.
    pub title: String,
    /// When it opens. After that it is the user's.
    pub size: kurbo::Size,
    /// It can't be made smaller than this.
    pub least: kurbo::Size,
    /// Whether the user can change its size.
    pub resizable: bool,
    /// Changing this changes the window. The user may change it back.
    pub full_screen: bool,
    /// It stays in front of other apps' windows.
    pub on_top: bool,
}

impl Window {
    /// A window that the user can resize, this wide and tall.
    pub fn new(key: impl Into<String>, title: impl Into<String>, width: f64, height: f64) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            size: kurbo::Size::new(width, height),
            least: kurbo::Size::new(width.min(360.0), height.min(320.0)),
            resizable: true,
            full_screen: false,
            on_top: false,
        }
    }
    /// Never smaller than this.
    pub fn least(mut self, width: f64, height: f64) -> Self {
        self.least = kurbo::Size::new(width, height);
        self
    }
    /// Whether the user can change its size.
    pub fn resizable(mut self, yes: bool) -> Self {
        self.resizable = yes;
        self
    }
    /// Whether it fills the screen.
    pub fn full_screen(mut self, yes: bool) -> Self {
        self.full_screen = yes;
        self
    }
    /// Whether it stays in front of other apps.
    pub fn on_top(mut self, yes: bool) -> Self {
        self.on_top = yes;
        self
    }
}

/// What the menu says that a text gets on a right click or a long press, for another language.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMenu {
    /// For taking the selected text away and copying it.
    pub cut: String,
    /// For copying the selected text.
    pub copy: String,
    /// For putting in what was copied.
    pub paste: String,
    /// For selecting everything.
    pub all: String,
}

impl Default for TextMenu {
    fn default() -> Self {
        Self { cut: "Cut".into(), copy: "Copy".into(), paste: "Paste".into(), all: "Select all".into() }
    }
}

/// What to ask the user for in the system's file window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileAsk {
    /// What the file window says at its top.
    pub title: String,
    /// Whether it is for one file, several, a folder or a new file.
    pub what: FileKind,
    /// Endings such as `png`; empty for any.
    pub endings: Vec<String>,
    /// Where it starts.
    pub folder: Option<PathBuf>,
}

/// What a file window is for.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileKind {
    /// One file that exists.
    #[default]
    One,
    /// Any number of files that exist.
    Many,
    /// A folder.
    Folder,
    /// A place to save to, with this name to begin with.
    Save(String),
}

/// The menus with each choice numbered in order, and the messages, whether each can be chosen, and its keys.
#[expect(clippy::type_complexity)]
pub(crate) fn numbered<M>(menus: Vec<Menu<M>>) -> (Vec<Menu<usize>>, Vec<(M, bool, Option<String>)>) {
    fn go<M>(m: Menu<M>, out: &mut Vec<(M, bool, Option<String>)>) -> Menu<usize> {
        let items = m.items.into_iter().map(|i| match i {
            Item::Choice { label, keys, message, enabled, checked } => {
                out.push((message, enabled, keys.clone()));
                Item::Choice { label, keys, message: out.len() - 1, enabled, checked }
            }
            Item::Line => Item::Line,
            Item::More(m) => Item::More(go(m, out)),
        });
        Menu { title: m.title, items: items.collect() }
    }
    let mut out = Vec::new();
    (menus.into_iter().map(|m| go(m, &mut out)).collect(), out)
}
