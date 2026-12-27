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
    /// Something that every app can do. The app isn't told.
    Does {
        /// What it does.
        what: Does,
        /// What it is called.
        label: String,
    },
}

/// What a menu item does by itself, with [`Item::does`]. Its keys are the usual ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Takes back the last change in the field that has the keyboard.
    Undo,
    /// Makes it again.
    Redo,
    /// Takes the selected text away and copies it.
    Cut,
    /// Copies the selected text.
    Copy,
    /// Puts in what was copied.
    Paste,
    /// Puts in only the text of what was copied, never files or a picture.
    PastePlain,
    /// Takes the selected text away.
    Delete,
    /// Selects everything.
    SelectAll,
    /// Reads the selected text aloud, or else the whole field that has the keyboard. Only macOS does.
    Speak,
    /// Ends that.
    StopSpeaking,
    /// Makes the window in front small, into the Dock or the task bar.
    Minimize,
    /// Makes it as large as the screen allows, or as it was before.
    Zoom,
    /// Fills the screen with it, or ends that.
    FullScreen,
    /// Brings all windows of the app to the front.
    AllToFront,
    /// Closes the window in front, as its button does.
    CloseWindow,
    /// Quits, after asking [`App::leaving`](crate::App::leaving).
    Quit,
}

impl Does {
    /// The keys for it on this system, if it has any.
    pub fn keys(self) -> Option<&'static str> {
        let mac = cfg!(target_os = "macos");
        Some(match self {
            Self::Undo => "primary+z",
            Self::Redo => "primary+shift+z",
            Self::Cut => "primary+x",
            Self::Copy => "primary+c",
            Self::Paste => "primary+v",
            Self::PastePlain if mac => "primary+shift+alt+v",
            Self::PastePlain => "primary+shift+v",
            Self::SelectAll => "primary+a",
            Self::Minimize if mac => "primary+m",
            Self::FullScreen if mac => "ctrl+meta+f",
            Self::FullScreen => "f11",
            Self::CloseWindow => "primary+w",
            Self::Quit => "primary+q",
            Self::Minimize | Self::Zoom | Self::AllToFront | Self::Delete | Self::Speak | Self::StopSpeaking => return None,
        })
    }

    /// The key that does the same, for what is done to a text.
    pub(crate) fn stroke(self) -> Option<crate::Input> {
        let text = matches!(self, Self::Undo | Self::Redo | Self::Cut | Self::Copy | Self::Paste | Self::SelectAll);
        let (key, mods) = crate::Key::parse(self.keys().filter(|_| text)?)?;
        Some(crate::Input::Key { key, mods })
    }
}

/// The menu with the app's name that every Mac app has. It says about, hide and quit by itself; `items` come after About.
/// Elsewhere there is no such menu, and `items` are the first menu, called `title`.
///
/// In the words, `{name}` is the app's name.
#[derive(Clone, Debug, PartialEq)]
pub struct AppMenu<M> {
    /// What the menu is called where it isn't the app's name.
    pub title: String,
    /// The app's own items, such as one for settings.
    pub items: Vec<Item<M>>,
    /// The version that About shows.
    pub version: Option<String>,
    /// For showing the app's name and version.
    pub about: String,
    /// For the menu of what other apps offer.
    pub services: String,
    /// For hiding this app.
    pub hide: String,
    /// For hiding all others.
    pub hide_others: String,
    /// For showing them again.
    pub show_all: String,
    /// For quitting.
    pub quit: String,
}

impl<M> Default for AppMenu<M> {
    fn default() -> Self {
        Self {
            title: "App".into(),
            items: Vec::new(),
            version: None,
            about: "About {name}".into(),
            services: "Services".into(),
            hide: "Hide {name}".into(),
            hide_others: "Hide Others".into(),
            show_all: "Show All".into(),
            quit: "Quit {name}".into(),
        }
    }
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
    /// Something that every app can do, in the app's words: `Item::does(Does::Copy, "Copy")`.
    pub fn does(what: Does, label: impl Into<String>) -> Self {
        Self::Does { what, label: label.into() }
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
    /// The picture is only a shape: macOS draws it in black or white, as the menu bar needs it.
    pub shape: bool,
}

impl<M> Tray<M> {
    /// An icon with a menu.
    pub fn new(icon: crate::Image, tooltip: impl Into<String>, menu: Menu<M>) -> Self {
        Self { icon, tooltip: tooltip.into(), menu, shape: false }
    }
    /// The picture is only a shape, for macOS to draw in black or white. Elsewhere it is shown as it is.
    pub fn shape(mut self) -> Self {
        self.shape = true;
        self
    }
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
    /// Where it opens: see [`Place::at`]. Without it, or when no screen is there any more, the system chooses. After that it
    /// is the user's.
    pub at: Option<kurbo::Point>,
    /// It opens as large as the screen allows. After that it is the user's.
    pub maximized: bool,
}

/// Where a window is, from [`App::placed`](crate::App::placed). Keep the numbers, and [`Window::placed`] opens one there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Its upper left corner among all screens, in the system's own measure. None where the system doesn't tell, as on
    /// Wayland and on phones.
    pub at: Option<kurbo::Point>,
    /// How large it is, in logical pixels.
    pub size: kurbo::Size,
    /// It is as large as the screen allows. The rest is then where it goes back to.
    pub maximized: bool,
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
            at: None,
            maximized: false,
        }
    }
    /// Opens it where it was, as [`App::placed`](crate::App::placed) told.
    pub fn placed(mut self, place: Place) -> Self {
        (self.at, self.size, self.maximized) = (place.at, place.size, place.maximized);
        self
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
    /// For opening the web address of a link.
    pub open_link: String,
    /// For copying it.
    pub copy_link: String,
    /// For telling the system's dictionary that a word isn't misspelled.
    pub learn: String,
    /// For showing the selected text, which is `{text}`, in the system's dictionary. Only macOS has one.
    pub look_up: String,
}

impl Default for TextMenu {
    fn default() -> Self {
        Self {
            cut: "Cut".into(),
            copy: "Copy".into(),
            paste: "Paste".into(),
            all: "Select all".into(),
            open_link: "Open link".into(),
            copy_link: "Copy link".into(),
            learn: "Learn spelling".into(),
            look_up: "Look up “{text}”".into(),
        }
    }
}

/// What the buttons of a window are called where Everglass draws them, for another language. See
/// [`App::merged_title_bar`](crate::App::merged_title_bar).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowButtons {
    /// For making the window small, into the task bar.
    pub minimize: String,
    /// For making it as large as the screen.
    pub maximize: String,
    /// For making it as large as it was before.
    pub restore: String,
    /// For closing it.
    pub close: String,
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self { minimize: "Minimize".into(), maximize: "Maximize".into(), restore: "Restore".into(), close: "Close window".into() }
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

/// What a numbered choice leads to.
pub(crate) enum Chosen<M> {
    Message(M),
    Does(Does),
}

/// A numbered choice, whether it can be chosen, and its keys.
pub(crate) type Numbered<M> = (Chosen<M>, bool, Option<String>);

/// The menus with each choice numbered in order. What every app can do is a choice like any other there.
pub(crate) fn numbered<M>(menus: Vec<Menu<M>>) -> (Vec<Menu<usize>>, Vec<Numbered<M>>) {
    fn go<M>(m: Menu<M>, out: &mut Vec<Numbered<M>>) -> Menu<usize> {
        let items = m.items.into_iter().map(|i| match i {
            Item::Choice { label, keys, message, enabled, checked } => {
                out.push((Chosen::Message(message), enabled, keys.clone()));
                Item::Choice { label, keys, message: out.len() - 1, enabled, checked }
            }
            Item::Does { what, label } => {
                let keys = what.keys().map(str::to_owned);
                out.push((Chosen::Does(what), true, keys.clone()));
                Item::Choice { label, keys, message: out.len() - 1, enabled: true, checked: false }
            }
            Item::Line => Item::Line,
            Item::More(m) => Item::More(go(m, out)),
        });
        Menu { title: m.title, items: items.collect() }
    }
    let mut out = Vec::new();
    (menus.into_iter().map(|m| go(m, &mut out)).collect(), out)
}
