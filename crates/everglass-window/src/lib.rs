//! Windows, graphics and system services for Everglass apps, on macOS, Windows, Linux, iOS and Android.

mod gpu;
mod system;
mod touch;

use std::sync::Arc;
use std::time::{Duration, Instant};

use accesskit_winit::{Adapter, Event as AccessEvent, WindowEvent as AccessWindowEvent};
use everglass_core::{App, Drive, Env, Fonts, Input, Key, Mods, Point, Runtime, Size, Theme, Vec2, WheelUnit};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use gpu::{Frame, Gpu};
use system::Clipboard;
use touch::Touches;

#[derive(Debug)]
enum Event {
    /// A message came from another thread.
    Wake,
    Access(AccessEvent),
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

/// Opens the app in a window and runs it until it is closed.
pub fn run<A: App>(name: &str, app: A) -> Result<(), Error> {
    start(name, app, EventLoop::with_user_event().build())
}

/// Runs the app on Android, from `android_main`.
#[cfg(target_os = "android")]
pub fn run_android<A: App>(name: &str, app: A, android: winit::platform::android::activity::AndroidApp) -> Result<(), Error> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    start(name, app, EventLoop::with_user_event().with_android_app(android).build())
}

fn start<A: App>(name: &str, app: A, events: Result<EventLoop<Event>, winit::error::EventLoopError>) -> Result<(), Error> {
    let events = events.map_err(|e| Error::new("There is no screen to open a window on", e))?;
    let proxy = events.create_proxy();
    let env = Env { touch: cfg!(any(target_os = "ios", target_os = "android")), ..Env::default() };
    let mut app = Runtime::new(app, env, Fonts::System);
    let wake = proxy.clone();
    app.set_waker(Box::new(move || {
        // The loop is gone once the app is closing, and then there is no one to wake.
        let _ = wake.send_event(Event::Wake);
    }));
    let mut shell = Shell {
        name: name.to_owned(),
        app: Box::new(app),
        proxy,
        started: Instant::now(),
        open: None,
        mods: ModifiersState::empty(),
        pointer: Point::ZERO,
        last_click: None,
        touches: Touches::default(),
        clipboard: Clipboard::default(),
        failed: None,
    };
    events.run_app(&mut shell).map_err(|e| Error::new("The window stopped", e))?;
    shell.failed.map_or(Ok(()), Err)
}

/// How long to wait before a frame that could not be shown is tried again.
const RETRY: Duration = Duration::from_millis(100);

struct Open {
    /// Dropped before the window it draws on. None while a phone has the app in the background.
    gpu: Option<Gpu>,
    access: Adapter,
    window: Arc<Window>,
    ime: bool,
    /// Nothing of the window can be seen, so nothing is drawn until it can.
    covered: bool,
    /// Something changed since the last frame that was shown.
    owed: bool,
    /// The last frame could not be shown, so the next waits a moment.
    missed: bool,
}

struct Shell {
    name: String,
    app: Box<dyn Drive>,
    proxy: EventLoopProxy<Event>,
    started: Instant,
    open: Option<Open>,
    mods: ModifiersState,
    pointer: Point,
    last_click: Option<(Instant, Point, u8)>,
    touches: Touches,
    clipboard: Clipboard,
    failed: Option<Error>,
}

impl Shell {
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), Error> {
        if let Some(open) = &mut self.open {
            open.gpu = Some(Gpu::new(open.window.clone())?);
            open.window.request_redraw();
            return Ok(());
        }
        // Assistive technology has to find the window complete, so it is shown after it is connected.
        let attributes = Window::default_attributes()
            .with_title(&self.name)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1100.0, 720.0))
            .with_min_inner_size(LogicalSize::new(360.0, 320.0));
        let window = Arc::new(events.create_window(attributes).map_err(|e| Error::new("The window could not be opened", e))?);
        let access = Adapter::with_event_loop_proxy(events, &window, self.proxy.clone());
        let gpu = Gpu::new(window.clone())?;
        self.open = Some(Open { gpu: Some(gpu), access, window, ime: false, covered: false, owed: true, missed: false });
        self.fit();
        self.draw()?;
        if let Some(open) = &self.open {
            open.window.set_visible(true);
        }
        Ok(())
    }

    /// Tells the app about its window.
    fn fit(&mut self) {
        let Some(open) = &self.open else { return };
        let scale = open.window.scale_factor();
        let size = open.window.inner_size().to_logical::<f64>(scale);
        let dark = open.window.theme() == Some(winit::window::Theme::Dark);
        let theme = if dark { Theme::dark() } else { Theme::light() };
        let env = Env { size: Size::new(size.width.max(1.0), size.height.max(1.0)), scale, theme, ..self.app.env().clone() };
        self.app.set_env(env);
    }

    fn draw(&mut self) -> Result<(), Error> {
        let now = self.now();
        self.app.tick(now);
        self.touches.coast(now, &mut *self.app);
        self.app.take_redraw();
        let caret = self.app.caret();
        let Some(open) = &mut self.open else { return Ok(()) };
        if let Some(gpu) = &mut open.gpu {
            open.missed = gpu.draw(&mut *self.app)? == Frame::Missed;
            open.owed = open.missed;
        }
        open.access.update_if_active(|| self.app.access_tree());
        if open.ime != caret.is_some() {
            open.ime = caret.is_some();
            open.window.set_ime_allowed(open.ime);
        }
        if let Some(c) = caret {
            open.window.set_ime_cursor_area(LogicalPosition::new(c.x0, c.y0), LogicalSize::new(1.0, c.height()));
        }
        Ok(())
    }

    /// Does what the app asked for, and draws again when something changed.
    fn follow(&mut self, events: &ActiveEventLoop) {
        if let Some(t) = self.app.take_copied() {
            self.clipboard.set(t);
        }
        if self.app.take_paste_request()
            && let Some(t) = self.clipboard.get()
        {
            self.app.handle(Input::Paste(t));
        }
        for url in self.app.take_opened() {
            system::open(&url);
        }
        if self.app.quitting() {
            events.exit();
        }
        let mut again = self.app.next_timer().map(|at| self.started + Duration::from_secs_f64(at.max(0.0)));
        if let Some(open) = &mut self.open {
            open.owed |= self.app.take_redraw();
            let moving = self.app.animating() || self.touches.coasting();
            if open.owed && (open.covered || open.missed) {
                // No one can see it, but a screen reader still reads it.
                open.access.update_if_active(|| self.app.access_tree());
            }
            if open.gpu.is_none() || open.covered {
                // It is drawn when it comes back.
            } else if open.missed {
                let soon = Instant::now() + RETRY;
                again = Some(again.map_or(soon, |a| a.min(soon)));
            } else if open.owed || moving {
                open.window.request_redraw();
            }
        }
        // Nothing runs until something happens or a timer is due.
        events.set_control_flow(again.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn give_up(&mut self, events: &ActiveEventLoop, e: Error) {
        self.failed = Some(e);
        events.exit();
    }

    fn mods(&self) -> Mods {
        let m = self.mods;
        Mods { shift: m.shift_key(), ctrl: m.control_key(), alt: m.alt_key(), meta: m.super_key() }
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

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.open(events) {
            self.give_up(events, e);
        }
        self.follow(events);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        if let Some(open) = &mut self.open {
            open.gpu = None;
        }
    }

    fn new_events(&mut self, events: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            let now = self.now();
            self.app.tick(now);
            if let Some(open) = &mut self.open {
                open.missed = false;
            }
            self.follow(events);
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Wake => {
                self.app.poll();
            }
            Event::Access(e) => match e.window_event {
                AccessWindowEvent::InitialTreeRequested => {
                    if let Some(open) = &mut self.open {
                        open.access.update_if_active(|| self.app.access_tree());
                    }
                }
                AccessWindowEvent::ActionRequested(r) => self.app.access(r),
                AccessWindowEvent::AccessibilityDeactivated => {}
            },
        }
        self.follow(events);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some(open) = &mut self.open {
            open.access.process_event(&open.window, &event);
        }
        let scale = self.app.env().scale;
        match event {
            WindowEvent::Occluded(covered) => {
                if let Some(open) = &mut self.open {
                    open.covered = covered;
                    open.owed |= !covered;
                    open.missed = false;
                }
            }
            WindowEvent::CloseRequested => return events.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    return self.give_up(events, e);
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.open.as_mut().and_then(|o| o.gpu.as_mut()) {
                    gpu.resize(size.width, size.height);
                }
                self.fit();
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::ThemeChanged(_) => self.fit(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f64>(scale);
                self.pointer = Point::new(p.x, p.y);
                self.app.handle(Input::Move(self.pointer));
            }
            WindowEvent::CursorLeft { .. } => self.app.handle(Input::Leave),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let at = self.pointer;
                let input = match state {
                    ElementState::Pressed => Input::Down { at, clicks: self.clicks(), shift: self.mods.shift_key() },
                    ElementState::Released => Input::Up(at),
                };
                self.app.handle(input);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (by, unit) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (Vec2::new(-f64::from(x), -f64::from(y)), WheelUnit::Lines),
                    MouseScrollDelta::PixelDelta(p) => {
                        let p = p.to_logical::<f64>(scale);
                        (Vec2::new(-p.x, -p.y), WheelUnit::Pixels)
                    }
                };
                self.app.handle(Input::Wheel { at: self.pointer, by, unit });
            }
            WindowEvent::Touch(t) => {
                let p = t.location.to_logical::<f64>(scale);
                let now = self.now();
                self.touches.touch(t.id, t.phase, Point::new(p.x, p.y), now, &mut *self.app);
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => self.app.handle(Input::Preedit(t)),
            WindowEvent::Ime(Ime::Commit(t)) => {
                self.app.handle(Input::Preedit(String::new()));
                self.app.handle(Input::Text(t));
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let mods = self.mods();
                let command = mods.ctrl && !mods.alt || mods.meta;
                let writes = event.text.as_ref().is_some_and(|t| !t.chars().any(char::is_control));
                // In a field a letter is text; anywhere else it may be a shortcut.
                if writes && !command && self.app.caret().is_some() {
                    self.app.handle(Input::Text(event.text.map(|t| t.to_string()).unwrap_or_default()));
                } else if let Some(key) = key(&event.logical_key) {
                    self.app.handle(Input::Key { key, mods });
                }
            }
            _ => {}
        }
        self.follow(events);
    }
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
            NamedKey::Space => Key::Char(' '),
            _ => return None,
        },
        WinitKey::Character(c) => Key::Char(c.to_lowercase().chars().next()?),
        _ => return None,
    })
}
