//! Windows, graphics and system services for Everglass apps, on macOS, Windows, Linux, iOS and Android.
#![warn(missing_docs)]

mod backdrop;
mod desktop;
#[cfg(feature = "sound")]
mod echo;
mod gpu;
#[cfg(feature = "location")]
mod locate;
#[cfg(not(feature = "location"))]
#[path = "no_locate.rs"]
mod locate;
mod one;
#[cfg(any(all(feature = "web", target_os = "linux"), all(test, unix)))]
#[cfg_attr(not(all(feature = "web", target_os = "linux")), allow(dead_code))]
mod relay;
#[cfg(all(feature = "shared", any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub mod shared;
#[cfg(not(all(feature = "shared", any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
#[path = "no_shared.rs"]
mod shared;
#[cfg(feature = "sound")]
mod sound;
#[cfg(not(feature = "sound"))]
#[path = "no_sound.rs"]
mod sound;
mod spelling;
mod still;
mod system;
mod title_bar;
mod touch;
mod web;

use std::sync::Arc;
use std::time::{Duration, Instant};

use accesskit_winit::{Adapter, Event as AccessEvent, WindowEvent as AccessWindowEvent};
use everglass_core::{
    App, Does, Drawing, Drive, Env, Fonts, Input, Key, KeyPlace, Mods, PaintMode, Place, Point, Pointer, Rect, Runtime, Size, SpellAsk,
    Vec2, WheelUnit, Window as WindowLike, choose_language, reads_right_to_left,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Fullscreen, ResizeDirection, Window, WindowId, WindowLevel};

use desktop::Desktop;
use gpu::{Frame, Gpu};
use system::Clipboard;
use touch::Touches;

#[derive(Debug)]
enum Event {
    /// A message came from another thread.
    Wake,
    Access(AccessEvent),
    /// The user answered a file window.
    Files(Vec<std::path::PathBuf>),
    /// A choice from the system's menu bar.
    Menu(usize),
    /// The user wants to quit.
    Quit,
    /// A choice from the tray's menu.
    Tray(usize),
    /// Keys that work everywhere.
    Global(String),
    /// What the dictionary said to a window's question.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), expect(dead_code, reason = "only there it takes a while"))]
    Spelled(String, SpellAsk, Vec<String>),
    /// The notification with this number was pressed.
    #[cfg_attr(any(target_os = "ios", target_os = "android"), expect(dead_code, reason = "there are none there yet"))]
    Noticed(u64),
    /// Another copy was started with these words.
    Opened(Vec<String>),
    /// The user asked their system for less motion, or for more again.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "the others are asked when a window comes to the front"))]
    Still,
    /// Files are held over a window, or were dropped on it.
    #[cfg(target_os = "linux")]
    Held(everglass_linux::Held),
    /// A shadow for one of the windows.
    #[cfg(target_os = "linux")]
    Shadow(Box<everglass_linux::Shadow>),
    /// The mouse on the button for maximizing, which Windows takes for one of its own.
    #[cfg(target_os = "windows")]
    OnButton(WindowId, everglass_windows::OnButton),
}

impl From<AccessEvent> for Event {
    fn from(e: AccessEvent) -> Self {
        Self::Access(e)
    }
}

/// Why a window could not be opened.
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl Error {
    fn new(what: &str, why: impl std::fmt::Display) -> Self {
        Self(format!("{what}: {why}"))
    }
}

/// Sees every input before the app does, to write it down.
pub type Watch = Box<dyn FnMut(&mut dyn Drive, &Input)>;

/// Opens the app in a window and runs it until it is closed.
pub fn run<A: App>(name: &str, app: A) -> Result<(), Error> {
    run_watched(name, app, None)
}

/// [`run`], with someone who sees what the user does.
pub fn run_watched<A: App>(name: &str, app: A, watch: Option<Watch>) -> Result<(), Error> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let first = match app.one_copy().map(|id| one::begin(&id, &words)) {
        Some(Ok(one::Copy::Second)) => return Ok(()),
        Some(Ok(one::Copy::First(l))) => Some(l),
        // Better two copies than none.
        Some(Err(e)) => {
            eprintln!("everglass: can't tell whether another copy runs: {e}");
            None
        }
        None => None,
    };
    // What takes long and doesn't need this thread is done beside it.
    std::thread::spawn(everglass_core::find_fonts);
    gpu::warm_up();
    let events = events(app.prefers_x11());
    if let (Some(first), Ok(events)) = (first, &events) {
        let to = events.create_proxy();
        // No one is left to tell when the app is closing.
        first.listen(move |words| drop(to.send_event(Event::Opened(words))));
    }
    start(name, Box::new(Runtime::new(app, environment(), Fonts::System)), watch, events)
}

/// Opens an app that has been running without a window, as it is.
pub fn run_begun(name: &str, app: Box<dyn Drive>, watch: Option<Watch>) -> Result<(), Error> {
    let events = events(app.prefers_x11());
    start(name, app, watch, events)
}

/// The loop that everything happens in.
#[cfg_attr(not(target_os = "linux"), expect(unused_variables, reason = "only Linux has two kinds of windows"))]
fn events(prefers_x11: bool) -> Result<EventLoop<Event>, winit::error::EventLoopError> {
    #[cfg(target_os = "linux")]
    if prefers_x11 && std::env::var("DISPLAY").is_ok_and(|d| x11_answers(&d)) {
        use winit::platform::x11::EventLoopBuilderExtX11;
        return EventLoop::with_user_event().with_x11().build();
    }
    EventLoop::with_user_event().build()
}

/// Whether anything is at this screen of X11, such as `:0`. A loop can only be made once, so it is looked for before.
#[cfg(target_os = "linux")]
fn x11_answers(display: &str) -> bool {
    match display.split_once(':') {
        Some(("" | "unix", rest)) => {
            let number = rest.split('.').next().unwrap_or(rest);
            std::os::unix::net::UnixStream::connect(format!("/tmp/.X11-unix/X{number}")).is_ok()
        }
        // One of another computer.
        found => found.is_some(),
    }
}

/// What an app is told about this system before its window is open.
pub fn environment() -> Env {
    Env {
        touch: cfg!(any(target_os = "ios", target_os = "android")),
        menu_bar: cfg!(any(target_os = "windows", target_os = "linux")),
        ..Env::default()
    }
}

/// Runs the app on Android, from `android_main`.
#[cfg(target_os = "android")]
pub fn run_android<A: App>(name: &str, app: A, android: winit::platform::android::activity::AndroidApp) -> Result<(), Error> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let app = Box::new(Runtime::new(app, environment(), Fonts::System));
    start(name, app, None, EventLoop::with_user_event().with_android_app(android).build())
}

fn start(
    name: &str,
    mut app: Box<dyn Drive>,
    watch: Option<Watch>,
    events: Result<EventLoop<Event>, winit::error::EventLoopError>,
) -> Result<(), Error> {
    let events = events.map_err(|e| Error::new("There is no screen to open a window on", e))?;
    let proxy = events.create_proxy();
    let wake = proxy.clone();
    app.set_waker(Box::new(move || {
        // The loop is gone once the app is closing, and then there is no one to wake.
        let _ = wake.send_event(Event::Wake);
    }));
    #[cfg(target_os = "macos")]
    if let Some(main) = objc2_foundation::MainThreadMarker::new() {
        let to = proxy.clone();
        // No one is left to tell when the app is closing.
        everglass_macos::on_link(main, move |link| drop(to.send_event(Event::Opened(vec![link]))));
    }
    still::listen(&proxy);
    #[cfg(target_os = "linux")]
    let drops = {
        let (to, shadows) = (proxy.clone(), proxy.clone());
        // No one is left to tell when the app is closing. Without it all else works.
        let held = move |held| drop(to.send_event(Event::Held(held)));
        let shadow = move |shadow| drop(shadows.send_event(Event::Shadow(Box::new(shadow))));
        everglass_linux::Drops::listen(events.owned_display_handle(), held, shadow).ok().flatten()
    };
    let mut shell = Shell {
        name: name.to_owned(),
        #[cfg(target_os = "linux")]
        drops,
        #[cfg(target_os = "linux")]
        over: None,
        // Its clock goes on from where it is.
        started: Instant::now().checked_sub(Duration::from_secs_f64(app.now())).unwrap_or_else(Instant::now),
        waiting: Some(app),
        desktop: Desktop::new(proxy.clone()),
        speller: spelling::Speller::new(proxy.clone()),
        voice: system::Voice::default(),
        sounds: sound::Sounds::new({
            let proxy = proxy.clone();
            // No one is left to wake when the app is closing.
            move || drop(proxy.send_event(Event::Wake))
        }),
        places: locate::Locator::new({
            let proxy = proxy.clone();
            // No one is left to wake when the app is closing.
            move || drop(proxy.send_event(Event::Wake))
        }),
        proxy,
        open: Vec::new(),
        mods: ModifiersState::empty(),
        alt: false,
        keys: Vec::new(),
        clipboard: Clipboard::default(),
        watch,
        failed: None,
    };
    events.run_app(&mut shell).map_err(|e| Error::new("The window stopped", e))?;
    shell.failed.map_or(Ok(()), Err)
}

/// How long to wait before a frame that could not be shown is tried again. It doubles each time, up to `REST`: with the
/// screen locked no frame can be shown for hours.
const RETRY: Duration = Duration::from_millis(100);
const REST: Duration = Duration::from_secs(3);

/// How long the system may take to bring an app to the front that it starts. Doing so shows a hidden app again.
const STARTING: Duration = Duration::from_secs(2);

/// So long macOS may take to hide an app. What it says of the window until then can be from before.
const LEAVING: Duration = Duration::from_secs(1);

/// Hiding the app with its window, or after it.
enum Dock {
    /// The app was still hidden when it was asked to hide, as macOS hadn't shown it yet after it was asked to. Then macOS
    /// does nothing, and shows it after all. So it is asked again once it is there, but not after this time: then it is
    /// the user who shows it.
    Crossing(Instant),
    /// The app is asked to hide with its window, and until then nothing says that they are back.
    Leaving(Instant),
    /// They are hidden.
    Gone,
    /// From then on.
    Later(Instant),
    /// The system takes a moment.
    Asked,
    Hidden,
}

/// One window.
struct Open {
    key: String,
    /// What the app last said it is like.
    like: WindowLike,
    app: Box<dyn Drive>,
    /// Dropped before the window it draws on. None while a phone has the app in the background.
    gpu: Option<Gpu>,
    access: Adapter,
    /// Dropped before the window they are in.
    webs: web::Webs,
    /// The desktop, seen through the window.
    backdrop: Option<backdrop::Backdrop>,
    /// Where the system's buttons are.
    #[cfg(target_os = "macos")]
    middle: title_bar::Middle,
    /// Where Everglass draws the window's buttons on Wayland, once the keyboard was in the window.
    #[cfg(target_os = "linux")]
    shadow: Option<everglass_linux::Shadow>,
    /// The layouts of Windows 11, where Everglass draws the window's buttons.
    #[cfg(target_os = "windows")]
    layouts: Option<everglass_windows::Layouts<Arc<Window>>>,
    window: Arc<Window>,
    ime: bool,
    /// Nothing of the window can be seen, so nothing is drawn until it can.
    covered: bool,
    /// The app hid it, and hasn't been told that it is back.
    hid: bool,
    /// It is hidden, so nothing is drawn.
    away: bool,
    /// How far hiding the app is, when that comes after hiding this window.
    dock: Option<Dock>,
    /// It was told to come to the front, which only works once the system shows it.
    coming: bool,
    /// Something changed since the last frame that was shown.
    owed: bool,
    /// The last frame could not be shown, so the next waits a moment.
    missed: bool,
    /// How long the next try waits.
    retry: Duration,
    /// What the window shows now; empty when it has to be drawn whatever it is.
    shown: Drawing,
    /// The scale it was drawn at.
    drawn_at: f64,
    pointer: Point,
    cursor: CursorIcon,
    /// The edge of a window without a frame that the pointer is on.
    edge: Option<ResizeDirection>,
    last_click: Option<(Instant, Point, u8)>,
    touches: Touches,
    /// The main button went down as the other one, with Control on a Mac.
    other: bool,
    /// Files being let go over the window, which come one by one.
    dropped: Vec<std::path::PathBuf>,
    /// Files are held over the window.
    held: bool,
    /// Where it is, and where it goes back to when it is as large as the screen.
    place: Place,
    /// What the app knows of that.
    told: Option<Place>,
    /// It was moved or resized: when the app is told, unless it moves on.
    moved: Option<Instant>,
    next_pulse: Instant,
}

/// Between two looks at where held files are.
const HOLD: Duration = Duration::from_millis(50);

/// Between two looks at pages that have a loop of their own.
const PAGES: Duration = Duration::from_millis(10);

struct Shell {
    name: String,
    /// Files dropped on Wayland. It uses the connection of the windows.
    #[cfg(target_os = "linux")]
    drops: Option<everglass_linux::Drops>,
    /// The window they are held over.
    #[cfg(target_os = "linux")]
    over: Option<WindowId>,
    /// The app, until its first window is open.
    waiting: Option<Box<dyn Drive>>,
    speller: spelling::Speller,
    voice: system::Voice,
    sounds: sound::Sounds,
    places: locate::Locator,
    proxy: EventLoopProxy<Event>,
    started: Instant,
    /// The first is the app's main window.
    open: Vec<Open>,
    mods: ModifiersState,
    /// Alt is held, and nothing else was pressed since.
    alt: bool,
    /// The keys that are down, and what each was when it went down: with Shift let go before it, it would be another one.
    keys: Vec<(PhysicalKey, Key)>,
    clipboard: Clipboard,
    desktop: Desktop,
    watch: Option<Watch>,
    failed: Option<Error>,
}

/// Which window of Wayland it is: where its `wl_surface` is in memory.
#[cfg(target_os = "linux")]
fn number(window: &Window) -> Option<usize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Wayland(h) => Some(h.surface.as_ptr() as usize),
        _ => None,
    }
}

/// For how long a window stays where it is before the app is told.
const STAYS: Duration = Duration::from_millis(300);

/// How many of the system's own units of place there are to a physical pixel's worth of `scale`: macOS places windows in
/// logical pixels over all screens, the others in physical ones.
fn unit(scale: f64) -> f64 {
    if cfg!(target_os = "macos") { scale } else { 1.0 }
}

/// Whether enough of the top of a window can be seen there to take hold of it.
fn within_reach(at: Point, wide: f64, screens: &[Rect]) -> bool {
    let top = Rect::new(at.x, at.y, at.x + wide, at.y + 28.0);
    screens.iter().map(|s| s.intersect(top)).any(|r| r.width() >= wide.min(100.0) && r.height() >= 14.0)
}

impl Open {
    fn new(
        events: &ActiveEventLoop,
        proxy: &EventLoopProxy<Event>,
        key: String,
        title: &str,
        like: WindowLike,
        app: Box<dyn Drive>,
        now: f64,
    ) -> Result<Self, Error> {
        // Assistive technology has to find the window complete, so it is shown after it is connected.
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(like.size.width, like.size.height))
            .with_min_inner_size(LogicalSize::new(like.least.width, like.least.height))
            .with_resizable(like.resizable)
            .with_maximized(like.maximized)
            .with_fullscreen(like.full_screen.then_some(Fullscreen::Borderless(None)))
            .with_window_level(level(like.on_top));
        let merged = app.merged_title_bar();
        let attributes = if merged { title_bar::merge(attributes) } else { attributes };
        let clear = cfg!(target_os = "macos") && app.shows_desktop();
        let window = Arc::new(
            events.create_window(attributes.with_transparent(clear)).map_err(|e| Error::new("The window could not be opened", e))?,
        );
        if merged {
            title_bar::center_buttons(&window);
        }
        #[cfg(target_os = "macos")]
        let middle = {
            let mut middle = title_bar::Middle::default();
            middle.follow(&window, app.title_bar_height());
            middle
        };
        let access = Adapter::with_event_loop_proxy(events, &window, proxy.clone());
        put(&window, &like);
        #[cfg(target_os = "windows")]
        let layouts = merged.then(|| title_bar::layouts(&window, proxy.clone())).flatten();
        let backdrop = clear.then(|| backdrop::Backdrop::new(&window)).flatten();
        let gpu = Gpu::new(window.clone(), clear)?;
        let mut open = Self {
            place: Place { at: like.at, size: like.size, maximized: like.maximized },
            told: None,
            moved: Some(Instant::now() + STAYS),
            key,
            like,
            app,
            gpu: Some(gpu),
            access,
            webs: web::Webs::default(),
            backdrop,
            #[cfg(target_os = "macos")]
            middle,
            #[cfg(target_os = "linux")]
            shadow: None,
            #[cfg(target_os = "windows")]
            layouts,
            window,
            ime: false,
            covered: false,
            hid: false,
            other: false,
            away: false,
            dock: None,
            coming: false,
            owed: true,
            missed: false,
            retry: RETRY,
            shown: Vec::new(),
            drawn_at: 0.0,
            pointer: Point::ZERO,
            cursor: CursorIcon::Default,
            edge: None,
            last_click: None,
            touches: Touches::default(),
            dropped: Vec::new(),
            held: false,
            next_pulse: Instant::now(),
        };
        // What came before there was a window woke no one.
        open.app.poll();
        open.fit();
        open.draw(now)?;
        let hides = open.app.take_shown(&open.key) == Some(false);
        if hides && open.window.is_visible().is_some() {
            // It starts without a window.
            open.away = true;
            open.hid = true;
            open.dock = Some(Dock::Later(Instant::now() + STARTING));
        } else {
            open.window.set_visible(true);
            if hides {
                open.hide(false);
            }
        }
        Ok(open)
    }

    /// Hides the window, and with it the app when it has no other.
    fn hide(&mut self, only: bool) {
        self.hid = true;
        let crossing = std::mem::take(&mut self.coming) && system::app_hidden();
        if self.window.is_visible().is_none() {
            // Wayland and phones can't, so it goes to the task bar where there is one, and is drawn as long as it is seen.
            return self.window.set_minimized(true);
        }
        self.away = true;
        // A window that is hidden with its app comes back with a click in the Dock.
        if only && system::hide_app() {
            let until = Instant::now() + LEAVING;
            self.dock.get_or_insert(if crossing { Dock::Crossing(until) } else { Dock::Leaving(until) });
        } else {
            self.window.set_visible(false);
        }
    }

    /// Hides the app too, for a window that is hidden already. Once the system shows the app again, the user has asked for it
    /// with a click in the Dock, and the window comes too.
    fn follow_dock(&mut self) {
        let hidden = system::app_hidden;
        self.dock = match self.dock.take() {
            _ if !self.away => None,
            Some(Dock::Crossing(_)) if !hidden() => {
                system::hide_app();
                Some(Dock::Leaving(Instant::now() + LEAVING))
            }
            Some(Dock::Crossing(at) | Dock::Leaving(at)) if at <= Instant::now() && hidden() => Some(Dock::Gone),
            // The user was faster, or the system didn't hide it.
            Some(Dock::Leaving(at)) if at <= Instant::now() => {
                self.back();
                None
            }
            Some(Dock::Gone) if !hidden() => {
                self.back();
                None
            }
            Some(Dock::Later(at)) if at <= Instant::now() => system::hide_app().then_some(Dock::Asked),
            Some(Dock::Asked) if hidden() => Some(Dock::Hidden),
            Some(Dock::Hidden) if !hidden() => {
                self.come();
                None
            }
            as_it_is => as_it_is,
        };
    }

    /// Shows the window in front of all others.
    fn come(&mut self) {
        self.back();
        system::show_app();
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.focus_window();
        self.coming = true;
    }

    /// The system says something that it only says of a window that can be seen. It may have been on its way when the window
    /// was hidden: then it isn't back, and an app that waits for its work to end without a window would wait for ever. Gives
    /// whether it is there. Wayland and phones can't hide a window, so there it always is.
    fn seen(&mut self) -> bool {
        let there = self.window.is_visible() != Some(false) && !matches!(self.dock, Some(Dock::Crossing(_) | Dock::Leaving(_)));
        if there {
            self.back();
        }
        there
    }

    /// It can be seen again, whoever brought it back.
    fn back(&mut self) {
        if std::mem::take(&mut self.away) {
            self.dock = None;
            self.owed = true;
            self.shown.clear();
        }
        if std::mem::take(&mut self.hid) {
            self.app.came_back();
        }
    }

    /// Tells the app where the window is, when that has changed.
    fn tell_place(&mut self) {
        self.moved = None;
        // Where it is while it fills the screen or is away is not where it belongs.
        if self.away || self.window.fullscreen().is_some() || self.window.is_minimized() == Some(true) {
            return;
        }
        self.place.maximized = self.window.is_maximized();
        if !self.place.maximized {
            let scale = self.window.scale_factor();
            let size = self.window.inner_size().to_logical::<f64>(scale);
            self.place.size = Size::new(size.width, size.height);
            self.place.at =
                self.window.outer_position().ok().map(|p| Point::new(f64::from(p.x) / unit(scale), f64::from(p.y) / unit(scale)));
        }
        if self.told != Some(self.place) {
            self.told = Some(self.place);
            self.app.placed(self.place);
        }
    }

    /// Changes the window where the app says it is different now. What the user changed stays until then.
    fn become_like(&mut self, like: WindowLike, name: &str) {
        let title = if like.title.is_empty() { name } else { &like.title };
        if self.window.title() != title {
            self.window.set_title(title);
        }
        if like.least != self.like.least {
            self.window.set_min_inner_size(Some(LogicalSize::new(like.least.width, like.least.height)));
        }
        if like.resizable != self.like.resizable {
            self.window.set_resizable(like.resizable);
        }
        if like.full_screen != self.like.full_screen {
            self.window.set_fullscreen(like.full_screen.then_some(Fullscreen::Borderless(None)));
        }
        if like.on_top != self.like.on_top {
            self.window.set_window_level(level(like.on_top));
        }
        self.like = like;
    }

    /// Tells the app about its window.
    fn fit(&mut self) {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let dark = self.window.theme() == Some(winit::window::Theme::Dark);
        let merged = self.app.merged_title_bar();
        let title_room = if merged { title_bar::room(&self.window) } else { Size::ZERO };
        let title_end = if merged { title_bar::end(&self.window, self.like.resizable) } else { Size::ZERO };
        let env = Env {
            size: Size::new(size.width.max(1.0), size.height.max(1.0)),
            scale,
            zoom: 1.0,
            dark,
            title_room,
            title_end,
            maximized: self.window.is_maximized(),
            desktop: self.backdrop.is_some() && backdrop::allowed(),
            reduced_motion: still::still(),
            scroll_bars: still::bars(),
            hides: self.window.is_visible().is_some(),
            ..self.app.env().clone()
        };
        self.app.set_env(env);
        self.dress();
        self.shown.clear();
    }

    /// The app may have chosen another look.
    fn dress(&mut self) {
        if let Some(b) = &mut self.backdrop {
            b.dress(self.app.env().theme.dark);
        }
        #[cfg(target_os = "macos")]
        self.middle.follow(&self.window, self.app.title_bar_height());
        #[cfg(target_os = "linux")]
        if let Some(s) = &mut self.shadow {
            let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
            let fills = self.window.is_maximized() || self.window.fullscreen().is_some();
            if s.fit((!fills).then(|| (size.width.round() as i32, size.height.round() as i32))) {
                // It waits for a frame, also when that looks like the last one.
                self.shown.clear();
                self.owed = true;
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(l) = &self.layouts {
            let env = self.app.env();
            let end = title_bar::end(&self.window, self.like.resizable);
            let there = self.like.resizable && end != Size::ZERO;
            let wide = self.window.inner_size().width;
            l.place(there.then(|| title_bar::maximize(wide, end, env.maximized, env.right_to_left, env.scale)));
        }
    }

    fn draw(&mut self, now: f64) -> Result<(), Error> {
        self.app.tick(now);
        self.dress();
        self.touches.coast(now, &mut *self.app);
        let news = self.app.take_redraw() || self.owed;
        let caret = self.app.caret();
        if let Some(gpu) = &mut self.gpu {
            let drawing = self.app.paint(PaintMode::Screen);
            // In another size nothing of the last frame is where it was.
            let scale = self.app.env().scale;
            if std::mem::replace(&mut self.drawn_at, scale) != scale {
                self.shown.clear();
            }
            // A frame that looks like the last one doesn't wake the graphics card.
            if drawing != self.shown {
                self.missed = gpu.draw(&drawing, &self.shown, scale)? == Frame::Missed;
                self.shown = if self.missed { Vec::new() } else { drawing };
                if !self.missed {
                    self.retry = RETRY;
                }
            } else {
                self.missed = false;
            }
            self.owed = self.missed;
        }
        // A pulse alone changes nothing that a screen reader reads.
        if news {
            self.access.update_if_active(|| self.app.access_tree());
        }
        if self.ime != caret.is_some() {
            self.ime = caret.is_some();
            self.window.set_ime_allowed(self.ime);
        }
        if let Some(c) = caret {
            let zoom = self.app.env().zoom;
            self.window.set_ime_cursor_area(LogicalPosition::new(c.x0 * zoom, c.y0 * zoom), LogicalSize::new(1.0, c.height() * zoom));
        }
        Ok(())
    }

    /// Asks for a frame when there is something new to show. Gives when to look again.
    fn wake(&mut self) -> Option<Instant> {
        self.owed |= self.app.take_redraw();
        let cursor = self.edge.map_or_else(|| icon(self.app.pointer()), CursorIcon::from);
        if cursor != self.cursor {
            self.cursor = cursor;
            self.window.set_cursor(cursor);
        }
        let moving = self.app.animating() || self.touches.coasting();
        let unseen = self.covered || self.away;
        if self.owed && (unseen || self.missed) {
            // No one can see it, but a screen reader still reads it.
            self.access.update_if_active(|| self.app.access_tree());
        }
        if self.gpu.is_none() || unseen {
            // It is drawn when it comes back.
        } else if self.missed {
            let wait = self.retry;
            self.retry = (wait * 2).min(REST);
            return Some(Instant::now() + wait);
        } else if self.owed || moving {
            self.window.request_redraw();
        } else if let Some(each) = self.app.pulsing() {
            // Smooth enough, at a part of the work.
            if Instant::now() >= self.next_pulse {
                self.next_pulse = Instant::now() + Duration::from_secs_f64(each);
                self.window.request_redraw();
            }
            let rest = self.gpu.as_mut().and_then(gpu::Gpu::rest);
            return Some(rest.map_or(self.next_pulse, |r| r.min(self.next_pulse)));
        } else {
            return self.gpu.as_mut().and_then(gpu::Gpu::rest);
        }
        None
    }

    /// Where the pointer is on the edge of a window that has no frame.
    fn on_edge(&self) -> Option<ResizeDirection> {
        let free = title_bar::OURS && self.app.merged_title_bar() && self.window.is_resizable();
        if !free || self.window.is_maximized() || self.window.fullscreen().is_some() {
            return None;
        }
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        title_bar::edge(self.pointer, Size::new(size.width, size.height))
    }

    fn clicks(&mut self) -> u8 {
        let now = Instant::now();
        let n = match self.last_click {
            Some((at, p, n)) if now - at < Duration::from_millis(450) && (p - self.pointer).hypot() < 5.0 => n % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, self.pointer, n));
        n
    }
}

/// Puts a new window where the app wants it, if that is still on a screen.
fn put(window: &Window, like: &WindowLike) {
    let Some(at) = like.at else { return };
    let screens = window.available_monitors().map(|m| {
        let (p, s, u) = (m.position(), m.size(), unit(m.scale_factor()));
        Rect::from_origin_size((f64::from(p.x) / u, f64::from(p.y) / u), (f64::from(s.width) / u, f64::from(s.height) / u))
    });
    let wide = like.size.width * window.scale_factor() / unit(window.scale_factor());
    if within_reach(at, wide, &screens.collect::<Vec<_>>()) {
        // Physical pixels are rounded by the system, so macOS gets its own.
        window.set_outer_position(if cfg!(target_os = "macos") {
            winit::dpi::Position::Logical(winit::dpi::LogicalPosition::new(at.x, at.y))
        } else {
            winit::dpi::Position::Physical(winit::dpi::PhysicalPosition::new(at.x as i32, at.y as i32))
        });
    } else if let Some(m) = window.current_monitor().or_else(|| window.primary_monitor()) {
        // The screen it was on may have been larger.
        let room = m.size().to_logical::<f64>(m.scale_factor());
        if like.size.width > room.width || like.size.height > room.height {
            let _ = window.request_inner_size(LogicalSize::new(like.size.width.min(room.width), like.size.height.min(room.height)));
        }
    }
}

fn level(on_top: bool) -> WindowLevel {
    if on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }
}

fn icon(p: Pointer) -> CursorIcon {
    match p {
        Pointer::Arrow => CursorIcon::Default,
        Pointer::Hand => CursorIcon::Pointer,
        Pointer::Text => CursorIcon::Text,
        Pointer::Grab => CursorIcon::Grab,
        Pointer::Grabbing => CursorIcon::Grabbing,
        Pointer::ResizeX => CursorIcon::ColResize,
        Pointer::ResizeY => CursorIcon::RowResize,
        Pointer::Cross => CursorIcon::Crosshair,
        Pointer::No => CursorIcon::NotAllowed,
    }
}

impl Shell {
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Tells every window when the user wants less motion, less transparency or bars that stay, or not any more.
    fn calm(&mut self) {
        let seen = |o: &Open| o.backdrop.is_some() && backdrop::allowed();
        let changed = |o: &&mut Open| {
            let env = o.app.env();
            (env.reduced_motion, env.scroll_bars, env.desktop) != (still::still(), still::bars(), seen(o))
        };
        self.open.iter_mut().filter(changed).for_each(Open::fit);
    }

    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), Error> {
        for o in &mut self.open {
            o.gpu = Some(Gpu::new(o.window.clone(), o.backdrop.is_some())?);
            o.shown.clear();
            o.window.request_redraw();
        }
        if let Some(mut app) = self.waiting.take() {
            let now = self.now();
            let wanted: Vec<String> = sys_locale::get_locales().collect();
            let language = choose_language(&wanted, &app.languages());
            let env = Env { right_to_left: reads_right_to_left(&language), language, ..app.env().clone() };
            app.set_env(env);
            let like = app.first_window();
            let title = if like.title.is_empty() { self.name.clone() } else { like.title.clone() };
            let first = Open::new(events, &self.proxy, String::new(), &title, like, app, now)?;
            self.open.push(first);
        }
        Ok(())
    }

    /// Opens and closes windows as the app says.
    fn follow_windows(&mut self, events: &ActiveEventLoop) -> Result<(), Error> {
        let Some(first) = self.open.first() else { return Ok(()) };
        let wanted = first.app.windows();
        let like = first.app.first_window();
        self.open[0].become_like(like, &self.name);
        let many = self.open.len() > 1;
        self.open.retain(|o| o.key.is_empty() || wanted.iter().any(|w| w.key == o.key));
        if many && wanted.is_empty() && self.open[0].away {
            self.open[0].dock = Some(Dock::Later(Instant::now()));
        }
        let now = self.now();
        for w in wanted {
            match self.open.iter_mut().find(|o| o.key == w.key) {
                Some(o) => o.become_like(w, &self.name),
                None => {
                    if self.open[0].away {
                        // The app was hidden with it, and only the window stays so.
                        self.open[0].window.set_visible(false);
                        system::show_app();
                    }
                    let env = self.open[0].app.env().in_window(w.size);
                    let app = self.open[0].app.open_window(&w.key, env);
                    let open = Open::new(events, &self.proxy, w.key.clone(), &w.title.clone(), w, app, now)?;
                    self.open.push(open);
                }
            }
        }
        Ok(())
    }

    /// Does what the app asked for, and draws again when something changed.
    fn follow(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.follow_windows(events) {
            return self.give_up(events, e);
        }
        let front = self.open.iter().position(|o| o.window.has_focus()).unwrap_or(0);
        let Some(o) = self.open.get_mut(front) else { return };
        self.sounds.follow(&mut *o.app);
        self.places.follow(&mut *o.app);
        if let Some(t) = o.app.take_copied() {
            self.clipboard.set(t);
        }
        if let Some(i) = o.app.take_copied_image() {
            self.clipboard.set_image(&i);
        }
        if o.app.take_paste_request() {
            let thing = o.app.takes_things().then(|| self.clipboard.thing()).flatten().map(Input::PasteThing);
            if let Some(input) = thing.or_else(|| self.clipboard.get().map(Input::Paste)) {
                if let Some(watch) = self.watch.as_mut().filter(|_| matches!(input, Input::PasteThing(_))) {
                    watch(&mut *o.app, &input);
                }
                o.app.handle(input);
            }
        }
        for url in o.app.take_opened() {
            system::open(&url);
        }
        for n in o.app.take_notices() {
            let to = self.proxy.clone();
            desktop::notify(&self.name, n, move |number| drop(to.send_event(Event::Noticed(number))));
        }
        for words in o.app.take_looked_up() {
            system::look_up(&words);
        }
        for text in o.app.take_said() {
            self.voice.say(text);
        }
        let does = o.app.take_does();
        for what in does {
            if self.does(events, front, what) {
                return;
            }
        }
        let only = self.open.len() == 1;
        for o in &mut self.open {
            // Also of a window that is covered, which isn't drawn until it is seen.
            #[cfg(target_os = "macos")]
            o.middle.follow(&o.window, o.app.title_bar_height());
            match o.app.take_shown(&o.key) {
                Some(true) => o.come(),
                Some(false) => o.hide(only),
                None => {}
            }
        }
        let Some(o) = self.open.get_mut(front) else { return };
        self.speller.follow(&o.key, &mut *o.app);
        self.desktop.follow(&self.name, &mut *o.app, &o.window);
        if o.app.quitting() {
            events.exit();
        }
        let timer = o.app.next_timer().map(|at| self.started + Duration::from_secs_f64(at.max(0.0)));
        let held = self.open.iter().any(|o| o.held).then(|| Instant::now() + HOLD);
        let dock = self
            .open
            .first()
            .and_then(|o| if let Some(Dock::Later(at) | Dock::Crossing(at) | Dock::Leaving(at)) = o.dock { Some(at) } else { None });
        let pages = self.open.iter().any(|o| o.webs.busy()).then(|| Instant::now() + PAGES);
        let views = self.open.iter().filter_map(|o| o.webs.again()).min();
        let moved = self.open.iter().filter_map(|o| o.moved).min();
        let retries = self.open.iter_mut().filter_map(Open::wake);
        let again = retries.chain(moved).chain(timer).chain(held).chain(dock).chain(pages).chain(views).chain(web::late()).min();
        // Nothing runs until something happens or a timer is due.
        events.set_control_flow(again.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    /// Does what a menu item does by itself. True when what follows was done too.
    fn does(&mut self, events: &ActiveEventLoop, front: usize, what: Does) -> bool {
        let w = &self.open[front].window;
        match what {
            Does::Minimize => w.set_minimized(true),
            Does::Zoom => w.set_maximized(!w.is_maximized()),
            Does::FullScreen => w.set_fullscreen(w.fullscreen().is_none().then_some(Fullscreen::Borderless(None))),
            Does::AllToFront => {
                if !system::all_to_front() {
                    self.open.iter().filter(|o| !o.away).for_each(|o| o.window.focus_window());
                }
            }
            Does::CloseWindow if front == 0 => {
                self.close(events);
                return true;
            }
            Does::CloseWindow => {
                let key = self.open[front].key.clone();
                self.open[0].app.close_window(&key);
            }
            Does::Quit => {
                self.quit(events);
                return true;
            }
            // What is done to a text is a key, and the app has it already.
            Does::Undo | Does::Redo | Does::Cut | Does::Copy | Does::Paste | Does::SelectAll => {}
            Does::PastePlain | Does::Delete | Does::Speak | Does::StopSpeaking => {}
        }
        false
    }

    /// Tells the app where its windows are now, before it may end.
    fn tell_places(&mut self) {
        self.open.iter_mut().filter(|o| o.moved.is_some()).for_each(Open::tell_place);
    }

    /// The user wants to quit, which may not be the same.
    fn quit(&mut self, events: &ActiveEventLoop) {
        self.tell_places();
        if self.open.first_mut().is_none_or(|o| o.app.ask_quit()) {
            return events.exit();
        }
        self.follow(events);
    }

    /// The user wants to close the app, which may have something to ask first.
    fn close(&mut self, events: &ActiveEventLoop) {
        self.tell_places();
        if self.open.first_mut().is_none_or(|o| o.app.ask_close()) {
            return events.exit();
        }
        self.follow(events);
    }

    fn give_up(&mut self, events: &ActiveEventLoop, e: Error) {
        self.failed = Some(e);
        events.exit();
    }

    fn mods(&self) -> Mods {
        let m = self.mods;
        Mods { shift: m.shift_key(), ctrl: m.control_key(), alt: m.alt_key(), meta: m.super_key() }
    }

    /// What the mouse does on the button for maximizing goes the way of all that it does.
    #[cfg(target_os = "windows")]
    fn on_button(&mut self, events: &ActiveEventLoop, window: WindowId, what: everglass_windows::OnButton) {
        use everglass_windows::OnButton;
        let device_id = winit::event::DeviceId::dummy();
        let press = |state| WindowEvent::MouseInput { device_id, state, button: MouseButton::Left };
        let event = match what {
            OnButton::At(x, y) => WindowEvent::CursorMoved { device_id, position: winit::dpi::PhysicalPosition::new(x.into(), y.into()) },
            OnButton::Down => press(ElementState::Pressed),
            OnButton::Up => press(ElementState::Released),
            OnButton::Gone => WindowEvent::CursorLeft { device_id },
        };
        self.window_event(events, window, event);
    }

    /// Files over a window on Wayland. Where they are comes with them, so no one has to ask for that.
    #[cfg(target_os = "linux")]
    fn shadow(&mut self, shadow: everglass_linux::Shadow) {
        let Some(o) = self.open.iter_mut().find(|o| number(&o.window) == Some(shadow.surface())) else { return };
        if o.shadow.is_none() && o.app.merged_title_bar() {
            o.shadow = Some(shadow);
            o.dress();
        }
    }

    #[cfg(target_os = "linux")]
    fn held(&mut self, held: everglass_linux::Held) {
        use everglass_linux::Held;
        let (Held::Over { surface, x, y } | Held::Dropped { surface, x, y, .. }) = held else {
            let over = self.over.take().and_then(|id| self.open.iter().position(|o| o.window.id() == id));
            return over.into_iter().for_each(|i| self.handle(i, Input::OverEnd));
        };
        let Some(i) = self.open.iter().position(|o| number(&o.window) == Some(surface)) else { return };
        let o = &self.open[i];
        let zoom = o.app.env().zoom;
        let at = Some(Point::new(x / zoom, y / zoom));
        self.over = matches!(held, Held::Over { .. }).then(|| o.window.id());
        let input = if let Held::Dropped { files, .. } = held { Input::Drop { at, files } } else { Input::Over(at) };
        self.handle(i, input);
    }

    /// Hands the app something that isn't meant for one of its windows.
    fn tell(&mut self, input: Input) {
        if !self.open.is_empty() {
            self.handle(0, input);
        }
    }

    /// Hands an input to a window's app.
    fn handle(&mut self, i: usize, input: Input) {
        let app = &mut *self.open[i].app;
        if let Some(watch) = &mut self.watch {
            watch(app, &input);
        }
        app.handle(input);
    }
}

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if let Some(main) = objc2_foundation::MainThreadMarker::new() {
            let to = self.proxy.clone();
            // No one is left to tell when the app is closing.
            everglass_macos::on_quit(main, move || drop(to.send_event(Event::Quit)));
        }
        if let Err(e) = self.open(events) {
            self.give_up(events, e);
        }
        self.follow(events);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        for o in &mut self.open {
            o.gpu = None;
        }
    }

    fn new_events(&mut self, events: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            let now = self.now();
            for o in &mut self.open {
                o.app.tick(now);
                o.missed = false;
                if o.moved.is_some_and(|at| at <= Instant::now()) {
                    o.tell_place();
                }
                // The system says that files are there, not where they go.
                if o.held {
                    o.app.handle(Input::Over(title_bar::mouse(&o.window, o.app.env().zoom)));
                }
            }
            self.follow(events);
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        // What comes now may start a timer.
        let now = self.now();
        self.open.iter_mut().for_each(|o| o.app.tick(now));
        match event {
            Event::Wake => {
                if let Some(o) = self.open.first_mut() {
                    o.app.poll();
                }
            }
            Event::Still => self.calm(),
            Event::Files(files) => {
                if let Some(o) = self.open.first_mut() {
                    self.desktop.asking = false;
                    o.app.answer_files(files);
                }
            }
            Event::Menu(n) => {
                let front = self.open.iter().position(|o| o.window.has_focus()).unwrap_or(0);
                if let Some(input) = self.open.get_mut(front).and_then(|o| o.app.choose(n)) {
                    self.handle(front, input);
                }
            }
            Event::Quit => return self.quit(events),
            Event::Tray(n) => {
                if let Some(o) = self.open.first_mut() {
                    o.app.choose_tray(n);
                }
            }
            Event::Global(keys) => self.tell(Input::Global(keys)),
            Event::Spelled(window, ask, found) => {
                if let Some(o) = self.open.iter_mut().find(|o| o.key == window) {
                    o.app.learn_spelling(ask, found);
                }
            }
            Event::Noticed(number) => {
                if let Some(o) = self.open.first_mut() {
                    o.app.notice_pressed(number);
                    o.come();
                }
            }
            #[cfg(target_os = "linux")]
            Event::Held(held) => self.held(held),
            #[cfg(target_os = "linux")]
            Event::Shadow(shadow) => self.shadow(*shadow),
            #[cfg(target_os = "windows")]
            Event::OnButton(window, what) => return self.on_button(events, window, what),
            Event::Opened(words) => {
                self.tell(Input::Opened(words));
                if let Some(o) = self.open.first_mut() {
                    o.come();
                }
            }
            Event::Access(e) => {
                let Some(o) = self.open.iter_mut().find(|o| o.window.id() == e.window_id) else { return };
                match e.window_event {
                    AccessWindowEvent::InitialTreeRequested => o.access.update_if_active(|| o.app.access_tree()),
                    AccessWindowEvent::ActionRequested(r) => o.app.access(r),
                    AccessWindowEvent::AccessibilityDeactivated => {}
                }
            }
        }
        self.follow(events);
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Before the windows go, however the app ended.
        #[cfg(target_os = "linux")]
        {
            self.open.iter_mut().for_each(|o| drop(o.shadow.take()));
            self.drops.take();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(o) = self.open.first_mut() {
            o.follow_dock();
        }
        for i in 0..self.open.len() {
            let files = std::mem::take(&mut self.open[i].dropped);
            if !files.is_empty() {
                self.open[i].held = false;
                let at = title_bar::mouse(&self.open[i].window, self.open[i].app.env().zoom);
                self.handle(i, Input::Drop { at, files });
                self.follow(events);
            }
        }
        // Pages live beside the window's events: whatever they did, this comes next.
        let mut told = false;
        let now = self.now();
        for o in &mut self.open {
            told |= o.webs.follow(&mut *o.app, &o.window, now);
            if o.webs.bared() {
                o.owed = true;
                o.shown.clear();
            }
        }
        if told {
            self.follow(events);
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(i) = self.open.iter().position(|o| o.window.id() == id) else { return };
        let now = self.now();
        let mods = self.mods();
        if matches!(&event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. })
            || matches!(&event, WindowEvent::KeyboardInput { event, .. } if event.logical_key != WinitKey::Named(NamedKey::Alt))
        {
            self.alt = false;
        }
        let o = &mut self.open[i];
        // After a while without a frame its clock is behind, and what comes now may start a timer.
        o.app.tick(now);
        o.access.process_event(&o.window, &event);
        let scale = o.app.env().scale;
        match event {
            WindowEvent::Occluded(covered) => {
                o.covered = covered;
                o.missed = false;
                if !covered {
                    o.owed = true;
                    o.shown.clear();
                    // The system may have brought it back, as with a click in the Dock.
                    let coming = std::mem::take(&mut o.coming);
                    if o.seen() && coming {
                        o.window.focus_window();
                    }
                }
            }
            WindowEvent::Focused(yes) => {
                self.alt = false;
                if yes {
                    o.coming = false;
                    o.seen();
                    still::ask();
                    self.calm();
                } else {
                    self.keys.clear();
                }
                self.handle(i, Input::Front(yes));
            }
            WindowEvent::CloseRequested if i == 0 => return self.close(events),
            WindowEvent::CloseRequested => {
                let key = o.key.clone();
                self.open[0].app.close_window(&key);
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = o.draw(now) {
                    return self.give_up(events, e);
                }
            }
            WindowEvent::Moved(_) => o.moved = Some(Instant::now() + STAYS),
            WindowEvent::Resized(size) => {
                o.moved = Some(Instant::now() + STAYS);
                if let Some(gpu) = &mut o.gpu {
                    gpu.resize(size.width, size.height);
                }
                o.fit();
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::ThemeChanged(_) => o.fit(),
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                let held = self.mods();
                self.handle(i, Input::Held(held));
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f64>(scale);
                o.pointer = Point::new(p.x, p.y);
                o.edge = o.on_edge();
                let to = Input::Move(o.pointer);
                self.handle(i, to);
            }
            WindowEvent::CursorLeft { .. } => {
                o.edge = None;
                self.handle(i, Input::Leave);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if state == ElementState::Pressed {
                    o.webs.pressed();
                }
                let at = o.pointer;
                if let Some(edge) = o.edge.filter(|_| state == ElementState::Pressed && button == MouseButton::Left) {
                    let _ = o.window.drag_resize_window(edge);
                    return;
                }
                let ours = title_bar::OURS && o.app.merged_title_bar();
                if ours && state == ElementState::Pressed && button == MouseButton::Right && o.app.moves_window(at) && !o.app.has_menu(at) {
                    // The system's menu for moving and closing it. X11 has none to ask for.
                    return o.window.show_window_menu(LogicalPosition::new(at.x, at.y));
                }
                if state == ElementState::Pressed && button == MouseButton::Left && !mods.ctrl && o.app.moves_window(at) {
                    if o.clicks() == 2 {
                        o.window.set_maximized(!o.window.is_maximized());
                    } else {
                        // Where the system can't, the window stays where it is.
                        let _ = o.window.drag_window();
                    }
                    return self.follow(events);
                }
                // Control and a press is the other button on a Mac.
                let other = button == MouseButton::Right || cfg!(target_os = "macos") && button == MouseButton::Left && mods.ctrl;
                if state == ElementState::Pressed && button == MouseButton::Left {
                    o.other = other;
                }
                let input = match state {
                    ElementState::Released
                        if button == MouseButton::Right || button == MouseButton::Left && std::mem::take(&mut o.other) =>
                    {
                        Input::ContextUp(at)
                    }
                    ElementState::Pressed if other => Input::Context(at),
                    ElementState::Pressed if button == MouseButton::Left => Input::Down { at, clicks: o.clicks(), mods },
                    ElementState::Released if button == MouseButton::Left => Input::Up(at),
                    _ if matches!(button, MouseButton::Back | MouseButton::Forward) => {
                        Input::Side { at, forward: button == MouseButton::Forward, down: state == ElementState::Pressed }
                    }
                    _ if button == MouseButton::Middle => Input::Middle { at, down: state == ElementState::Pressed },
                    _ => return,
                };
                self.handle(i, input);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (by, unit) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (Vec2::new(-f64::from(x), -f64::from(y)), WheelUnit::Lines),
                    MouseScrollDelta::PixelDelta(p) => {
                        let p = p.to_logical::<f64>(scale);
                        (Vec2::new(-p.x, -p.y), WheelUnit::Pixels)
                    }
                };
                let at = o.pointer;
                if mods.primary() && o.app.zooms(at) {
                    let pixels = if unit == WheelUnit::Lines { by.y * 40.0 } else { by.y };
                    self.handle(i, Input::Zoom { at, by: (-pixels / 300.0).exp() });
                } else {
                    self.handle(i, Input::Wheel { at, by, unit });
                }
            }
            // Two fingers on a trackpad.
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() && delta > -1.0 => {
                let at = o.pointer;
                self.handle(i, Input::Zoom { at, by: 1.0 + delta });
            }
            WindowEvent::DroppedFile(file) => o.dropped.push(file),
            // One for each file.
            WindowEvent::HoveredFile(_) => {
                if !std::mem::replace(&mut o.held, true) {
                    let at = title_bar::mouse(&o.window, o.app.env().zoom);
                    self.handle(i, Input::Over(at));
                }
            }
            WindowEvent::HoveredFileCancelled => {
                o.held = false;
                self.handle(i, Input::OverEnd);
            }
            WindowEvent::Touch(t) => {
                let p = t.location.to_logical::<f64>(scale);
                o.touches.touch(t.id, t.phase, Point::new(p.x, p.y), now, &mut *o.app);
            }
            WindowEvent::Ime(Ime::Preedit(text, selected)) => self.handle(i, Input::Preedit { text, selected }),
            WindowEvent::Ime(Ime::Commit(t)) => {
                self.handle(i, Input::Preedit { text: String::new(), selected: None });
                self.handle(i, Input::Text(t));
            }
            // Alt by itself shows a menu bar that waits. With anything else in between it is for that.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.logical_key == WinitKey::Named(NamedKey::Alt) && !cfg!(target_os = "macos") =>
            {
                let down = event.state == ElementState::Pressed;
                if !down && std::mem::take(&mut self.alt) {
                    self.handle(i, Input::Alt);
                } else if down && !event.repeat {
                    self.alt = !(mods.ctrl || mods.shift || mods.meta);
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                // Option writes letters on a Mac; elsewhere Alt alone is for shortcuts, and AltGr comes with Control or as itself.
                let alone = mods.alt && !mods.ctrl && !cfg!(target_os = "macos");
                let command = mods.ctrl && !mods.alt || mods.meta || alone;
                let writes = event.text.as_ref().is_some_and(|t| !t.chars().any(char::is_control));
                let named = key(&event.logical_key);
                if let Some(key) = &named {
                    self.keys.retain(|k| k.0 != event.physical_key);
                    self.keys.push((event.physical_key, key.clone()));
                }
                if cfg!(debug_assertions) && named == Some(Key::Char('i')) && mods.primary() && mods.shift {
                    let on = !o.app.inspecting();
                    o.app.set_inspect(on);
                } else if o.app.takes_keys() {
                    // The program behind the picture hears of the key, and then of what it writes.
                    if let Some(key) = named {
                        self.handle(i, Input::KeyPlace(key_place(event.physical_key, event.location)));
                        // AltGr, which comes as Control and Alt, only chose the letter.
                        let mods = if writes && !command && mods.ctrl { Mods { ctrl: false, alt: false, ..mods } } else { mods };
                        self.handle(i, Input::Key { key, mods });
                    }
                    if writes && !command && self.open[i].app.takes_keys() {
                        self.handle(i, Input::Text(event.text.map(|t| t.to_string()).unwrap_or_default()));
                    }
                } else if writes && !command && o.app.caret().is_some() {
                    // In a field a letter is text; anywhere else it may be a shortcut.
                    self.handle(i, Input::Text(event.text.map(|t| t.to_string()).unwrap_or_default()));
                } else if let Some(key) = named {
                    self.handle(i, Input::Key { key, mods });
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Released => {
                if let Some(k) = self.keys.iter().position(|k| k.0 == event.physical_key) {
                    let key = self.keys.remove(k).1;
                    self.handle(i, Input::KeyPlace(key_place(event.physical_key, event.location)));
                    self.handle(i, Input::KeyUp { key, mods });
                }
            }
            _ => {}
        }
        self.follow(events);
    }
}

fn key_place(key: PhysicalKey, at: KeyLocation) -> KeyPlace {
    let code = match key {
        // Their names are those of browsers, but for these two.
        PhysicalKey::Code(KeyCode::SuperLeft) => "MetaLeft".into(),
        PhysicalKey::Code(KeyCode::SuperRight) => "MetaRight".into(),
        PhysicalKey::Code(c) => format!("{c:?}"),
        PhysicalKey::Unidentified(_) => String::new(),
    };
    KeyPlace { code, keypad: at == KeyLocation::Numpad }
}

fn key(k: &WinitKey) -> Option<Key> {
    Some(match k {
        WinitKey::Named(n) => match n {
            NamedKey::Enter => Key::Enter,
            NamedKey::Tab => Key::Tab,
            NamedKey::Escape | NamedKey::BrowserBack | NamedKey::GoBack => Key::Escape,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Delete => Key::Delete,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::Insert => Key::Insert,
            NamedKey::Space => Key::Char(' '),
            // F1 to F24.
            other => Key::F(format!("{other:?}").strip_prefix('F')?.parse().ok()?),
        },
        WinitKey::Character(c) => Key::Char(c.to_lowercase().chars().next()?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_only_where_it_can_be_taken_hold_of() {
        // A second screen to the left of the first, and lower.
        let screens = [Rect::new(0.0, 0.0, 1440.0, 900.0), Rect::new(-1920.0, 200.0, 0.0, 1280.0)];
        let there = |x: f64, y: f64| within_reach(Point::new(x, y), 600.0, &screens);
        assert!(there(100.0, 100.0) && there(-1900.0, 300.0) && there(-300.0, 400.0), "also across both");
        assert!(there(1300.0, 100.0), "partly outside, as the user left it");
        assert!(!there(1400.0, 100.0) && !there(100.0, 890.0) && !there(100.0, -40.0), "nothing to take hold of");
        assert!(!there(-1900.0, 100.0) && !there(3000.0, 100.0), "beside every screen");
        assert!(!within_reach(Point::ZERO, 600.0, &[]));
    }
}
