use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use kurbo::Size;

use crate::el::El;
use crate::image::Image;
use crate::input::{Key, Mods};
use crate::menu::{AppMenu, Does, FileAsk, Menu, Place, TextMenu, Tray, Window, WindowButtons};
use crate::text::TextEngine;
use crate::theme::Theme;

/// An app: its state, the messages that change it and what it looks like.
pub trait App: Sized + 'static {
    /// Everything that can happen to the app.
    type Msg: Clone + Send + 'static;

    /// Changes the app's state after something happened. [`Cx`] asks for what is outside of it: files, timers, other threads.
    fn update(&mut self, msg: Self::Msg, cx: &mut Cx<Self::Msg>);
    /// What the app looks like now. It is asked again after every message.
    fn view(&self, env: &Env) -> El<Self::Msg>;

    /// Runs once, before the first view.
    fn start(&mut self, _cx: &mut Cx<Self::Msg>) {}
    /// Keyboard shortcuts: keys that nothing on screen took.
    fn key(&self, _key: &Key, _mods: Mods) -> Option<Self::Msg> {
        None
    }
    /// The same for the window with this [`Window::key`], for an app with several. The first one's is empty.
    fn key_in(&self, _window: &str, key: &Key, mods: Mods) -> Option<Self::Msg> {
        self.key(key, mods)
    }
    /// The menu bar.
    fn menus(&self) -> Vec<Menu<Self::Msg>> {
        Vec::new()
    }
    /// The menu bar while the window with this [`Window::key`] is in front, for an app with several. The first one's is empty.
    fn menus_in(&self, _window: &str) -> Vec<Menu<Self::Msg>> {
        self.menus()
    }
    /// The app's own items and words in the menu that has its name on macOS. Elsewhere its items are the first menu.
    fn app_menu(&self) -> AppMenu<Self::Msg> {
        AppMenu::default()
    }

    /// Keeps the menu bar that is drawn in the window away until Alt is pressed by itself. The keys of its items work all the
    /// same. On macOS the bar is the system's and always there.
    fn menu_bar_waits(&self) -> bool {
        false
    }

    /// A few letters on the app's icon in the Dock of macOS, such as how much is unread. Elsewhere nothing is shown.
    fn badge(&self) -> Option<String> {
        None
    }

    /// An icon in the system's tray, or in the menu bar on macOS.
    fn tray(&self) -> Option<Tray<Self::Msg>> {
        None
    }
    /// Keys that work while another app is in front, such as `primary+shift+space`. Choose rare ones: the system gives
    /// them to the first app that asks. On Linux they need X11.
    fn global_keys(&self) -> Vec<(String, Self::Msg)> {
        Vec::new()
    }
    /// With a name such as `com.example.notes`, only one copy of the app runs. Another one that is started hands what it
    /// was started with to [`opened`](Self::opened) of the first, and ends.
    fn one_copy(&self) -> Option<String> {
        None
    }
    /// The app was started again while it runs: with a file, a link, or nothing. Its window comes to the front. What the
    /// first copy was started with is in `std::env::args`. A link that macOS opens with the app always comes here.
    fn opened(&self, _words: &[String]) -> Option<Self::Msg> {
        None
    }
    /// What the first window is like: its title, size, smallest size, and whether it fills the screen or stays in front.
    fn first_window(&self) -> Window {
        Window::new("", "", 1100.0, 720.0)
    }
    /// The user wants to close the first window, or to quit. Without a message that ends the app. With one it stays, and
    /// the app can ask whether to save and then call [`Cx::quit`].
    fn closing(&self) -> Option<Self::Msg> {
        None
    }
    /// The user wants to quit, from a menu or with its keys, and not only to close the window. Without this it is the same as
    /// [`closing`](Self::closing). An app that goes on without a window calls [`Cx::hide`] for the one and ends for the other.
    fn leaving(&self) -> Option<Self::Msg> {
        self.closing()
    }

    /// A window is back after [`Cx::hide`], whoever brought it: [`Cx::show`], a click in the Dock or the task bar, or the app
    /// being started again. [`Cx::window`] says which one it is.
    fn came_back(&self) -> Option<Self::Msg> {
        None
    }

    /// The languages the app has words in, the one it was written in first. The system's own is chosen from them, and
    /// sets [`Env::language`] and which way it is read. Without any it is `en`.
    fn languages(&self) -> Vec<String> {
        Vec::new()
    }
    /// The language the user chose in the app, instead of the system's.
    fn language(&self) -> Option<String> {
        None
    }
    /// The words of the menu that text has by itself.
    fn text_menu(&self, _env: &Env) -> TextMenu {
        TextMenu::default()
    }
    /// What the window's buttons are called, where Everglass draws them.
    fn window_buttons(&self, _env: &Env) -> WindowButtons {
        WindowButtons::default()
    }
    /// The windows that are open besides the first. [`view`](Self::view) draws each: [`Env::window`] says which.
    fn windows(&self) -> Vec<Window> {
        Vec::new()
    }
    /// The user closed one of them. The app stops listing it.
    fn closed(&self, _window: &str) -> Option<Self::Msg> {
        None
    }
    /// Where a window is now, once it stays there: after it opened, and after it was moved or got another size. The key is
    /// empty for the first. Keep it, and give it to [`Window::placed`] at the next start.
    fn placed(&self, _window: &str, _place: Place) -> Option<Self::Msg> {
        None
    }
    /// The app's own colours. [`Env::theme`] has them, so the ready-made controls take them too. `dark` is what the system
    /// is. It is asked again whenever something happened to the app, so a user can choose another look in it.
    fn theme(&self, dark: bool) -> Theme {
        if dark { Theme::dark() } else { Theme::light() }
    }
    /// How many times larger than usual the app shows everything, as a browser does with its page: 1.25 is a quarter larger.
    /// It is the same in all windows, and is kept between 0.5 and 3. The view finds less room in [`Env::size`] then, and web
    /// pages become larger too. For the text alone there is [`Env::text_scale`], which is the user's.
    fn zoom(&self) -> f64 {
        1.0
    }
    /// Draw up to the top edge of the window instead of below a title bar. On macOS the system's buttons lie over the start of
    /// the top edge, and [`Env::title_room`] says how much to leave free there. On Windows and Linux Everglass draws the
    /// window's buttons over its end, and [`Env::title_end`] says how much. Mark what drags the window with
    /// [`El::moves_window`](crate::El::moves_window): two presses on it make the window as large as the screen.
    fn merged_title_bar(&self) -> bool {
        false
    }
    /// With [`App::merged_title_bar`] on macOS: how tall the row is that the system's buttons are in the middle of, 28 to 100
    /// points on the screen. None is as tall as in the apps of the system, 52. They stay as far from the side as from the top,
    /// as the system has them, and [`Env::title_room`] then says this height and how wide that is.
    /// It counts with [`App::zoom`], as everything in the view does: 64 with a zoom of 1.25 is 80 on the screen, and the
    /// buttons, which stay as large as they are, are in the middle of those. It is asked again whenever something happened
    /// to the app. Other systems don't ask: Everglass draws the buttons there.
    fn title_bar_height(&self) -> Option<f64> {
        None
    }
    /// Let the desktop show through where [`El::desktop_fill`](crate::El::desktop_fill) says, as the sidebars of macOS do. macOS
    /// only so far. It is asked when a window opens. The system has more to do for such a window, so say it only when
    /// something in the app uses it.
    fn shows_desktop(&self) -> bool {
        false
    }
    /// On a Linux desktop with Wayland, run as an app for X11 instead, where XWayland is there for those: for what needs
    /// X11, such as web pages in a window. It is asked once, when the app starts. It has a price: on a screen with a scale
    /// such as 1.25 many desktops draw such windows smaller and make them larger, so they look blurred.
    fn prefers_x11(&self) -> bool {
        false
    }
    /// Fonts the app brings, as the bytes of their files. They come before the system's.
    fn fonts(&self) -> Vec<(FontUse, Vec<u8>)> {
        Vec::new()
    }
}

/// How much room there is, for views that arrange themselves differently on a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
    /// A phone, or a window as narrow as one (under 600).
    Compact,
    /// A tablet, or a small window (under 1024).
    Medium,
    /// A computer's window.
    Wide,
}

/// What a font of the app's own is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontUse {
    /// All text. The name the font has inside its file.
    Text(&'static str),
    /// Code. The name the font has inside its file.
    Mono(&'static str),
}

/// Everything about the outside that a view may depend on. Set it, and the app is in that situation.
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    /// The [`Window::key`] of the window, empty for the first.
    pub window: String,
    /// In logical pixels. With [`Env::zoom`] these are larger, so there are fewer.
    pub size: Size,
    /// Physical pixels in a logical one.
    pub scale: f64,
    /// How many times larger everything is, from [`App::zoom`]. `size`, `scale`, `title_room` and `title_end` count with it.
    pub zoom: f64,
    /// Whether the system is dark. What the app looks like is its own choice: see [`Env::theme`].
    pub dark: bool,
    /// The colours, from [`App::theme`]. Setting them has no effect: set [`Env::dark`].
    pub theme: Theme,
    /// The user's text size, 1 being normal.
    pub text_scale: f32,
    /// Fingers rather than a mouse.
    pub touch: bool,
    /// Reading starts at the right, as in Arabic.
    pub right_to_left: bool,
    /// What the app speaks, such as `en` or `pt-BR`: one of [`App::languages`].
    pub language: String,
    /// The user asked their system for less motion.
    pub reduced_motion: bool,
    /// The user's system keeps the bars of what scrolls in sight. Elsewhere they are seen while it scrolls.
    pub scroll_bars: bool,
    /// Stands longer, accented text in for the app's own, to find what breaks when it is translated.
    pub pseudo: bool,
    /// The app draws its menu bar itself, as the system has none.
    pub menu_bar: bool,
    /// A window can be hidden while the app goes on. Wayland and phones can't.
    pub hides: bool,
    /// What the window's own buttons cover at the start of the top edge: how wide and how tall. Nothing unless
    /// [`App::merged_title_bar`] is on and the system has it.
    pub title_room: Size,
    /// What the window's buttons cover at the end of the top edge, where Everglass draws them: on Windows and Linux with
    /// [`App::merged_title_bar`]. Nothing in full screen, and nothing when the menu bar is above the view and has them.
    pub title_end: Size,
    /// The window is as large as the screen allows.
    pub maximized: bool,
    /// The desktop is seen through what has a [`desktop_fill`](crate::El::desktop_fill). It isn't where the system has no such
    /// windows, the user asked for less transparency, or [`App::shows_desktop`] is off.
    pub desktop: bool,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            window: String::new(),
            size: Size::new(1100.0, 720.0),
            scale: 1.0,
            zoom: 1.0,
            dark: false,
            theme: Theme::light(),
            text_scale: 1.0,
            touch: false,
            right_to_left: false,
            language: "en".into(),
            reduced_motion: false,
            scroll_bars: false,
            pseudo: false,
            menu_bar: false,
            hides: true,
            title_room: Size::ZERO,
            title_end: Size::ZERO,
            maximized: false,
            desktop: false,
        }
    }
}

impl Env {
    /// The same in another window, which is this large on the screen.
    pub fn in_window(&self, size: Size) -> Self {
        Self { size: size / self.zoom, ..self.clone() }
    }
    /// The same with everything so many times larger than usual.
    pub(crate) fn zoomed(&self, zoom: f64) -> Self {
        let by = zoom / self.zoom;
        Self {
            size: self.size / by,
            scale: self.scale * by,
            title_room: self.title_room / by,
            title_end: self.title_end / by,
            zoom,
            ..self.clone()
        }
    }
    /// Whether there is as much room as on a phone, a tablet or a computer.
    pub fn class(&self) -> SizeClass {
        match self.size.width {
            w if w < 600.0 => SizeClass::Compact,
            w if w < 1024.0 => SizeClass::Medium,
            _ => SizeClass::Wide,
        }
    }
}

/// Where text gets its letters from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    /// The computer's own fonts.
    System,
    /// Only the ones built in, so pictures are the same on every machine. Latin, Greek and Cyrillic.
    Bundled,
}

/// A message for the system's notifications.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// The line in bold.
    pub title: String,
    /// What is below it.
    pub body: String,
    /// Its number, when the app wants to know that it was pressed.
    pub number: Option<u64>,
    /// It comes without a sound.
    pub quiet: bool,
}

impl Notice {
    /// One with the system's sound.
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self { title: title.into(), body: body.into(), number: None, quiet: false }
    }
    /// Without a sound.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
}

/// Something the app asked the outside to do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    Copy(String),
    CopyImage(Image),
    Paste,
    Open(String),
    Notify(Notice),
    Quit,
    /// Pastes only text.
    PastePlain,
    /// Reads this aloud, or ends that.
    Say(Option<String>),
    /// Shows this in the system's dictionary.
    LookUp(String),
    /// Hides the first window, or ends the app where that can't be.
    HideOrQuit,
    /// The window with this key is shown and comes to the front, or is hidden.
    Show(String, bool),
    /// What the window does by itself.
    System(Does),
    /// For the video with this key, in this window or in whichever has it.
    Seek(Option<String>, String, f64),
    /// For the web view with this key, in this window or in whichever has it.
    Web(Option<String>, String, crate::web::WebDo),
}

pub(crate) type Waker = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

/// A message from another thread, and whether the work it comes from was stopped.
pub(crate) type Sent<M> = (Option<Arc<AtomicBool>>, M);

/// Sends messages to the app from another thread.
pub struct Proxy<M> {
    pub(crate) pass: Arc<dyn Fn(Sent<M>) -> bool + Send + Sync>,
    pub(crate) waker: Waker,
}

impl<M> Clone for Proxy<M> {
    fn clone(&self) -> Self {
        Self { pass: self.pass.clone(), waker: self.waker.clone() }
    }
}

impl<M> Proxy<M> {
    /// False when the app is gone.
    pub fn send(&self, m: M) -> bool {
        self.pass(None, m)
    }

    fn pass(&self, from: Option<Arc<AtomicBool>>, m: M) -> bool {
        let sent = (self.pass)((from, m));
        if let Some(wake) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            wake();
        }
        sent
    }
}

impl<M: Send + 'static> Proxy<M> {
    pub(crate) fn new(tx: Sender<Sent<M>>) -> Self {
        Self { pass: Arc::new(move |m| tx.send(m).is_ok()), waker: Arc::default() }
    }
}

/// Work that goes on in a thread of its own, from [`Cx::work`].
pub struct Work<M> {
    proxy: Proxy<M>,
    stop: Arc<AtomicBool>,
}

impl<M> Work<M> {
    /// Sends the app a message. False when the work was stopped or the app is gone: then it is time to return.
    pub fn send(&self, m: M) -> bool {
        !self.stopped() && self.proxy.pass(Some(self.stop.clone()), m)
    }
    /// Whether someone has stopped this work, so that it can end.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// A message that comes later.
pub(crate) struct Timer<M> {
    pub at: f64,
    pub key: Option<String>,
    /// It comes again after so many seconds.
    pub every: Option<f64>,
    pub m: M,
}

/// What an update did to timers and work, in order.
pub(crate) enum Later<M> {
    Timer(Timer<M>),
    Work(String, Arc<AtomicBool>),
    Stop(String),
    /// Everything whose key begins like this.
    StopAll(String),
    Sound(crate::sound::Ask<M>),
    Locate(String, crate::located::Then<M>),
    Notify(Notice, M),
}

/// The work that goes on, by its key. It is told to stop when the app ends.
#[derive(Default)]
pub(crate) struct Running(HashMap<String, Arc<AtomicBool>>);

impl<M: 'static> Later<M> {
    /// The same for the app that the part with this name belongs to.
    fn map<N>(self, name: &str, f: impl Fn(M) -> N + 'static) -> Later<N> {
        match self {
            Later::Timer(t) => Later::Timer(Timer { at: t.at, key: t.key.map(|k| within(name, &k)), every: t.every, m: f(t.m) }),
            Later::Work(k, stop) => Later::Work(within(name, &k), stop),
            Later::Stop(k) => Later::Stop(within(name, &k)),
            Later::StopAll(k) => Later::StopAll(within(name, &k)),
            Later::Sound(ask) => Later::Sound(ask.map(|k| within(name, &k), f)),
            Later::Locate(k, then) => Later::Locate(within(name, &k), Box::new(move |place| f(then(place)))),
            Later::Notify(n, m) => Later::Notify(n, f(m)),
        }
    }
}

/// What a key of a part is for the whole app.
fn within(name: &str, key: &str) -> String {
    format!("{name}/{key}")
}

/// How [`Cx::reveal_as`] scrolls. As it is made it goes there at once, and no further than until the element can be seen.
///
/// ```
/// use everglass_core::Reveal;
/// // A tab in the middle of its row, while the page around it only scrolls when it has to.
/// let tab = Reveal::new().middle_across();
/// // A message in the middle of the chat.
/// let message = Reveal::new().middle().gliding();
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    pub(crate) across: bool,
    pub(crate) down: bool,
    pub(crate) glide: bool,
}

impl Reveal {
    /// At once, and only as far as needed.
    pub fn new() -> Self {
        Self::default()
    }
    /// In the middle from top to bottom, also when it can be seen already. What is taller than the box starts at its top.
    pub fn middle(mut self) -> Self {
        self.down = true;
        self
    }
    /// In the middle from left to right, also when it can be seen already.
    pub fn middle_across(mut self) -> Self {
        self.across = true;
        self
    }
    /// Moves there where the user can follow it. With less motion it goes at once, and a user who scrolls stops it.
    pub fn gliding(mut self) -> Self {
        self.glide = true;
        self
    }
}

/// What is done on the screen of one window.
pub(crate) enum Want {
    Focus(String),
    Reveal(String, Reveal),
    Row(String, usize, Reveal),
    Insert(Insert),
    Select(String, std::ops::Range<usize>),
}

impl Running {
    pub fn stop_all(&mut self, begin: &str) {
        self.0.retain(|k, stop| {
            let stays = !k.starts_with(begin);
            if !stays {
                stop.store(true, Ordering::SeqCst);
            }
            stays
        });
    }
    pub fn stop(&mut self, key: &str) {
        if let Some(stop) = self.0.remove(key) {
            stop.store(true, Ordering::SeqCst);
        }
    }
    pub fn begin(&mut self, key: String, stop: Arc<AtomicBool>) {
        // What nobody else holds has ended.
        self.0.retain(|_, s| Arc::strong_count(s) > 1);
        self.0.insert(key, stop);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.values().for_each(|s| s.store(true, Ordering::SeqCst));
    }
}

/// What an update can ask for besides changing the state.
pub struct Cx<M> {
    pub(crate) now: f64,
    pub(crate) proxy: Proxy<M>,
    pub(crate) tasks: Arc<AtomicUsize>,
    pub(crate) later: Vec<Later<M>>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) asks: Vec<Asked<M>>,
    /// For the window with this key, or the one it happened in.
    pub(crate) wants: Vec<(Option<String>, Want)>,
    /// Where it happened.
    pub(crate) window: Option<String>,
    /// The window that was named for what is asked now.
    pub(crate) to: Option<String>,
}

/// A field's key, and what to write at its caret, given the text before and after it.
pub(crate) type Insert = (String, Box<dyn FnOnce(&str, &str) -> String>);

/// A question for the system's file window, and what to do with the answer.
pub(crate) type Asked<M> = (FileAsk, Box<dyn FnOnce(Vec<PathBuf>) -> M>);

/// The app and what its windows share.
pub(crate) struct Shared<A: App> {
    pub app: A,
    /// Goes up with every message, so each window knows when to look again.
    pub version: u64,
    pub timers: Vec<Timer<A::Msg>>,
    pub running: Running,
    pub effects: Vec<Effect>,
    /// What other windows still have to do.
    pub wants: Vec<(String, Want)>,
    pub asks: VecDeque<Asked<A::Msg>>,
    pub sounds: crate::sound::Sounds<A::Msg>,
    pub locating: crate::located::Locating<A::Msg>,
    /// What pressing a notification says, by its number.
    pub notices: VecDeque<(u64, A::Msg)>,
    pub proxy: Proxy<A::Msg>,
    pub rx: Receiver<Sent<A::Msg>>,
    pub tasks: Arc<AtomicUsize>,
    pub text: TextEngine,
}

impl<M: Send + 'static> Cx<M> {
    /// Seconds on the app's clock. In a window it follows real time; in a test or an agent's hands, theirs.
    pub fn now(&self) -> f64 {
        self.now
    }
    /// The key of the window where this happened, empty for the first: where something was pressed or chosen, or which one is
    /// back. None for what comes from outside of the windows: a timer, work, a sound, the tray, an answer.
    pub fn window(&self) -> Option<&str> {
        self.window.as_deref()
    }
    /// Everything asked for in here that is about the screen is for the window with this key, empty for the first:
    /// [`focus`](Self::focus), [`reveal`](Self::reveal), [`reveal_row`](Self::reveal_row), [`insert`](Self::insert),
    /// [`select`](Self::select), [`web`](Self::web), [`show`](Self::show) and [`hide`](Self::hide). The app may have opened
    /// that window in the same update. For one that isn't there nothing is done.
    ///
    /// Without this it is the window where it happened, or the first one for what came from outside. `show` and `hide` are
    /// always for the first one then.
    pub fn in_window<T>(&mut self, key: impl Into<String>, f: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.to.replace(key.into());
        let out = f(self);
        self.to = before;
        out
    }
    /// Hands over to a part of the app that has messages of its own, as [`El::map`] does for what it looks like. Whatever the
    /// part starts or asks for comes back as its message, and `map` makes one of the app's from it.
    ///
    /// `name` keeps parts of the same kind apart: a timer, work or sound with the key `load` in the part `left` is
    /// `left/load` for the app.
    ///
    /// [`El::map`]: crate::El::map
    pub fn part<N: Send + 'static, T>(
        &mut self,
        name: impl Into<String>,
        map: impl Fn(N) -> M + Clone + Send + Sync + 'static,
        f: impl FnOnce(&mut Cx<N>) -> T,
    ) -> T {
        let name = name.into();
        let (pass, of) = (self.proxy.pass.clone(), map.clone());
        let mut inner = Cx {
            now: self.now,
            proxy: Proxy { pass: Arc::new(move |(from, m)| pass((from, of(m)))), waker: self.proxy.waker.clone() },
            tasks: self.tasks.clone(),
            later: Vec::new(),
            effects: std::mem::take(&mut self.effects),
            asks: Vec::new(),
            wants: std::mem::take(&mut self.wants),
            window: self.window.clone(),
            to: self.to.clone(),
        };
        let out = f(&mut inner);
        (self.effects, self.wants) = (inner.effects, inner.wants);
        self.later.extend(inner.later.into_iter().map(|l| l.map(&name, map.clone())));
        self.asks.extend(inner.asks.into_iter().map(|(ask, then)| {
            let map = map.clone();
            let then: Box<dyn FnOnce(Vec<PathBuf>) -> M> = Box::new(move |files| map(then(files)));
            (ask, then)
        }));
        out
    }
    /// Stops all timers, work and sounds with a key that a [`part`](Self::part) with this name has started, such as when its
    /// window was closed. What was started without a key still comes.
    pub fn stop_part(&mut self, name: &str) {
        self.later.push(Later::StopAll(within(name, "")));
    }
    fn want(&mut self, what: Want) {
        self.wants.push((self.to.clone(), what));
    }
    /// Sends a message later, on the app's clock.
    pub fn after(&mut self, seconds: f64, m: M) {
        self.later.push(Later::Timer(Timer { at: self.now + seconds, key: None, every: None, m }));
    }
    /// Sends a message later, unless this or [`stop`](Self::stop) is called with the same key before: what is done once
    /// someone stops typing.
    pub fn after_quiet(&mut self, key: impl Into<String>, seconds: f64, m: M) {
        let key = key.into();
        self.later.push(Later::Stop(key.clone()));
        self.later.push(Later::Timer(Timer { at: self.now + seconds, key: Some(key), every: None, m }));
    }
    /// Sends a message every so many seconds, on the app's clock, until [`stop`](Self::stop) with the same key. Starting it
    /// again starts it over. When the app couldn't run for a while it comes once, not for every time it was missed.
    pub fn every(&mut self, key: impl Into<String>, seconds: f64, m: M) {
        let (key, seconds) = (key.into(), seconds.max(0.001));
        self.later.push(Later::Stop(key.clone()));
        self.later.push(Later::Timer(Timer { at: self.now + seconds, key: Some(key), every: Some(seconds), m }));
    }
    /// Starts work on another thread that may take long and send many messages: a download, a socket, an answer that comes
    /// word by word. It stops what was started with the same key before. Once it is stopped nothing it sent arrives any more.
    pub fn work(&mut self, key: impl Into<String>, work: impl FnOnce(&Work<M>) + Send + 'static) {
        let key = key.into();
        let stop = Arc::new(AtomicBool::new(false));
        self.later.push(Later::Stop(key.clone()));
        self.later.push(Later::Work(key, stop.clone()));
        let w = Work { proxy: self.proxy.clone(), stop };
        std::thread::spawn(move || work(&w));
    }
    /// Stops the timer, the work, the sound, the microphone or the question where the user is with this key. Work finds out from [`Work::send`] or [`Work::stopped`].
    pub fn stop(&mut self, key: impl Into<String>) {
        self.later.push(Later::Stop(key.into()));
    }
    /// Sends messages to the app from another thread.
    pub fn proxy(&self) -> Proxy<M> {
        self.proxy.clone()
    }
    /// Does slow work on another thread, and sends what it returns.
    pub fn spawn(&mut self, work: impl FnOnce() -> M + Send + 'static) {
        /// Counts the task as over even when it panics.
        struct Done(Arc<AtomicUsize>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let proxy = self.proxy.clone();
        self.tasks.fetch_add(1, Ordering::SeqCst);
        let done = Done(self.tasks.clone());
        std::thread::spawn(move || {
            proxy.send(work());
            drop(done);
        });
    }
    /// Copies text.
    pub fn copy(&mut self, text: impl Into<String>) {
        self.effects.push(Effect::Copy(text.into()));
    }
    /// Copies a picture.
    pub fn copy_image(&mut self, image: &Image) {
        self.effects.push(Effect::CopyImage(image.clone()));
    }
    /// Opens a web address in the user's browser, or a `mailto:` in their mail program. Nothing else is opened:
    /// [`opens_outside`](crate::opens_outside) says what is.
    pub fn open(&mut self, url: impl Into<String>) {
        self.effects.push(Effect::Open(url.into()));
    }
    /// Shows a notification of the system.
    pub fn notify(&mut self, title: impl Into<String>, body: impl Into<String>) {
        self.effects.push(Effect::Notify(Notice::new(title, body)));
    }
    /// Shows this notification of the system, and sends the message, if there is one, when the user presses it:
    /// `cx.notify_as(Notice::new("Done", "Nothing to do for you.").quiet(), None)`.
    pub fn notify_as(&mut self, notice: Notice, pressed: Option<M>) {
        match pressed {
            Some(m) => self.later.push(Later::Notify(notice, m)),
            None => self.effects.push(Effect::Notify(Notice { number: None, ..notice })),
        }
    }
    /// Shows a notification of the system, and sends the message when the user presses it. The window comes to the front
    /// then. The last hundred are remembered for as long as the app runs.
    pub fn notify_then(&mut self, title: impl Into<String>, body: impl Into<String>, pressed: M) {
        self.notify_as(Notice::new(title, body), Some(pressed));
    }
    /// Asks for files in the system's file window. The answer is empty when the user cancels.
    pub fn ask_files(&mut self, ask: FileAsk, then: impl FnOnce(Vec<PathBuf>) -> M + 'static) {
        self.asks.push((ask, Box::new(then)));
    }
    /// Scrolls until the element with this key can be seen.
    pub fn reveal(&mut self, key: impl Into<String>) {
        self.reveal_as(key, Reveal::default());
    }
    /// The same, and says where it ends up and how it goes there.
    pub fn reveal_as(&mut self, key: impl Into<String>, how: Reveal) {
        self.want(Want::Reveal(key.into(), how));
    }
    /// Scrolls the list with this key until this row can be seen, whether it was built before or not.
    pub fn reveal_row(&mut self, key: impl Into<String>, row: usize) {
        self.reveal_row_as(key, row, Reveal::default());
    }
    /// The same, and says where the row ends up and how it goes there.
    pub fn reveal_row_as(&mut self, key: impl Into<String>, row: usize, how: Reveal) {
        self.want(Want::Row(key.into(), row, how));
    }
    /// Brings the first window, or the one of [`in_window`](Self::in_window), to the front: from the Dock or the task bar, from behind other windows, or after
    /// [`hide`](Self::hide).
    pub fn show(&mut self) {
        self.effects.push(Effect::Show(self.to.clone().unwrap_or_default(), true));
    }
    /// Hides the first window, or the one of [`in_window`](Self::in_window). Messages, timers, menus and the tray go on, and nothing is drawn. It comes back with
    /// [`show`](Self::show), when the app is started again with [`App::one_copy`], and on macOS with a click on its icon in
    /// the Dock. Wayland can't hide a window: there it is only made small.
    pub fn hide(&mut self) {
        self.effects.push(Effect::Show(self.to.clone().unwrap_or_default(), false));
    }
    /// Hides the first window as [`hide`](Self::hide) does, for an app that goes on beside its window. Where a window can't be
    /// hidden, on Wayland and phones, it ends the app: it would stay in the task bar otherwise, though the user closed it.
    pub fn hide_or_quit(&mut self) {
        self.effects.push(Effect::HideOrQuit);
    }
    /// Ends the app, without asking [`App::closing`].
    pub fn quit(&mut self) {
        self.effects.push(Effect::Quit);
    }
    /// Writes in the field with this key, where its caret is and over what is selected, as if it was pasted there. `words`
    /// gets the text before and after it, to know whether a space is needed.
    pub fn insert(&mut self, key: impl Into<String>, words: impl FnOnce(&str, &str) -> String + 'static) {
        self.want(Want::Insert((key.into(), Box::new(words))));
    }
    /// Selects these bytes of the text in the field or editor with this key, and scrolls to them. An empty range puts the
    /// caret there.
    pub fn select(&mut self, key: impl Into<String>, range: std::ops::Range<usize>) {
        self.want(Want::Select(key.into(), range));
    }
    /// Moves the keyboard to the element with this key.
    pub fn focus(&mut self, key: impl Into<String>) {
        self.want(Want::Focus(key.into()));
    }
}
