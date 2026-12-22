use std::path::PathBuf;

/// A menu of the app's menu bar. On macOS it is the system's; elsewhere it is drawn at the top of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu<M> {
    pub title: String,
    pub items: Vec<Item<M>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item<M> {
    Choice {
        label: String,
        /// Like `primary+shift+s`. Pressing it chooses the item.
        keys: Option<String>,
        message: M,
        enabled: bool,
        checked: bool,
    },
    Line,
    More(Menu<M>),
}

impl<M> Menu<M> {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), items: Vec::new() }
    }
    pub fn item(mut self, i: Item<M>) -> Self {
        self.items.push(i);
        self
    }
    pub fn line(self) -> Self {
        self.item(Item::Line)
    }
    pub fn more(self, m: Menu<M>) -> Self {
        self.item(Item::More(m))
    }
}

impl<M> Item<M> {
    pub fn new(label: impl Into<String>, message: M) -> Self {
        Self::Choice { label: label.into(), keys: None, message, enabled: true, checked: false }
    }
    pub fn keys(mut self, k: impl Into<String>) -> Self {
        if let Self::Choice { keys, .. } = &mut self {
            *keys = Some(k.into());
        }
        self
    }
    pub fn enabled(mut self, yes: bool) -> Self {
        if let Self::Choice { enabled, .. } = &mut self {
            *enabled = yes;
        }
        self
    }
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
    pub icon: crate::Image,
    pub tooltip: String,
    pub menu: Menu<M>,
}

/// A window: one an app has open besides its first one, or what the first one is like. The app says what there is, and
/// opening, closing and changing them follows from that.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub key: String,
    /// Empty for the app's name.
    pub title: String,
    /// When it opens. After that it is the user's.
    pub size: kurbo::Size,
    /// It can't be made smaller than this.
    pub least: kurbo::Size,
    pub resizable: bool,
    /// Changing this changes the window. The user may change it back.
    pub full_screen: bool,
    /// It stays in front of other apps' windows.
    pub on_top: bool,
}

impl Window {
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
    pub fn least(mut self, width: f64, height: f64) -> Self {
        self.least = kurbo::Size::new(width, height);
        self
    }
    pub fn resizable(mut self, yes: bool) -> Self {
        self.resizable = yes;
        self
    }
    pub fn full_screen(mut self, yes: bool) -> Self {
        self.full_screen = yes;
        self
    }
    pub fn on_top(mut self, yes: bool) -> Self {
        self.on_top = yes;
        self
    }
}

/// What the menu says that a text gets on a right click or a long press, for another language.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMenu {
    pub cut: String,
    pub copy: String,
    pub paste: String,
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
    pub title: String,
    pub what: FileKind,
    /// Endings such as `png`; empty for any.
    pub endings: Vec<String>,
    /// Where it starts.
    pub folder: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileKind {
    #[default]
    One,
    Many,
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
