//! What a computer's desktop offers beside windows: the menu bar, the tray, file windows and notifications.

use everglass_core::{Drive, Notice};
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use crate::Event;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod real {
    #[cfg(target_os = "macos")]
    use everglass_core::AppMenu;
    use everglass_core::{FileKind, Item, Menu, Tray};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
    #[cfg(target_os = "macos")]
    use tray_icon::menu::AboutMetadata;
    use tray_icon::menu::{
        CheckMenuItem, IsMenuItem, Menu as Bar, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
        accelerator::{Accelerator, KeyAccelerator},
    };
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    use super::*;

    pub(crate) struct Desktop {
        proxy: EventLoopProxy<Event>,
        #[cfg(target_os = "macos")]
        bar: Option<(Vec<Menu<usize>>, AppMenu<usize>, Bar)>,
        #[cfg(target_os = "macos")]
        badge: Option<String>,
        tray: Option<(Tray<usize>, TrayIcon)>,
        /// The keys that work everywhere, and what the system knows them by. Made when the app first has some.
        keys: Option<(Vec<String>, GlobalHotKeyManager, Vec<HotKey>)>,
        /// A file window is open.
        pub asking: bool,
    }

    impl Desktop {
        pub fn new(proxy: EventLoopProxy<Event>) -> Self {
            let to = proxy.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let id = e.id.0.as_str();
                let event = match id.strip_prefix("tray-") {
                    Some(n) => n.parse().ok().map(Event::Tray),
                    None if id == "quit" => Some(Event::Quit),
                    None => id.parse().ok().map(Event::Menu),
                };
                if let Some(e) = event {
                    // No one is left to tell when the app is closing.
                    let _ = to.send_event(e);
                }
            })));
            Self {
                proxy,
                #[cfg(target_os = "macos")]
                bar: None,
                #[cfg(target_os = "macos")]
                badge: None,
                tray: None,
                keys: None,
                asking: false,
            }
        }

        /// Makes the system's menus, tray and file window what the app says.
        pub fn follow(&mut self, name: &str, app: &mut dyn Drive, window: &Window) {
            #[cfg(target_os = "macos")]
            {
                let (menus, own) = (app.menus(), app.app_menu());
                if self.bar.as_ref().is_none_or(|b| b.0 != menus || b.1 != own) {
                    self.bar = mac_bar(name, &menus, &own).map(|bar| (menus, own, bar));
                }
                let badge = app.badge();
                if self.badge != badge {
                    crate::system::badge(badge.as_deref());
                    self.badge = badge;
                }
            }
            self.follow_keys(app.global_keys());
            let tray = app.tray();
            if self.tray.as_ref().map(|t| &t.0) != tray.as_ref() {
                self.tray = tray.and_then(|t| {
                    let made = make_tray(name, &t)?;
                    Some((t, made))
                });
            }
            if !self.asking
                && let Some(ask) = app.asked_files()
            {
                self.asking = true;
                let mut d = rfd::AsyncFileDialog::new().set_title(&ask.title).set_parent(window);
                if let Some(f) = &ask.folder {
                    d = d.set_directory(f);
                }
                if !ask.endings.is_empty() {
                    d = d.add_filter(ask.endings.join(", "), &ask.endings);
                }
                // It has to be opened from here, and is waited for elsewhere.
                let answer: std::pin::Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>> = match &ask.what {
                    FileKind::One => one(d.pick_file()),
                    FileKind::Folder => one(d.pick_folder()),
                    FileKind::Save(name) => one(d.set_file_name(name).save_file()),
                    FileKind::Many => {
                        let f = d.pick_files();
                        Box::pin(async move { f.await.unwrap_or_default() })
                    }
                };
                let to = self.proxy.clone();
                std::thread::spawn(move || {
                    let files = pollster::block_on(answer).iter().map(|f| f.path().to_owned()).collect();
                    let _ = to.send_event(Event::Files(files));
                });
            }
        }
    }

    impl Desktop {
        fn follow_keys(&mut self, wanted: Vec<String>) {
            if wanted.is_empty() && self.keys.is_none() || self.keys.as_ref().is_some_and(|k| k.0 == wanted) {
                return;
            }
            let manager = match self.keys.take() {
                Some((_, manager, old)) => {
                    let _ = manager.unregister_all(&old);
                    manager
                }
                None => match GlobalHotKeyManager::new() {
                    Ok(m) => m,
                    Err(e) => return eprintln!("everglass: keys that work everywhere aren't there: {e}"),
                },
            };
            let mut known = Vec::new();
            for keys in &wanted {
                let made = keys.replace("primary", "CmdOrCtrl").parse::<HotKey>().map_err(|e| e.to_string());
                match made.and_then(|k| manager.register(k).map(|()| k).map_err(|e| e.to_string())) {
                    Ok(k) => known.push((k, keys.clone())),
                    // Most likely another app has them.
                    Err(e) => eprintln!("everglass: {keys} can't work everywhere: {e}"),
                }
            }
            let hot = known.iter().map(|k| k.0).collect();
            let to = self.proxy.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if let Some((_, keys)) = known.iter().find(|k| k.0.id() == e.id).filter(|_| e.state == HotKeyState::Pressed) {
                    let _ = to.send_event(Event::Global(keys.clone()));
                }
            }));
            self.keys = Some((wanted, manager, hot));
        }
    }

    fn one(
        f: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static,
    ) -> std::pin::Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>> {
        Box::pin(async move { f.await.into_iter().collect() })
    }

    /// `primary+shift+s` as the system's menus have it. One it doesn't know is left out; the app still takes the keys.
    fn accelerator(keys: &str) -> Option<Accelerator> {
        keys.replace("primary", "CmdOrCtrl").parse().ok()
    }

    /// The same for a sign that isn't a key of its own on every keyboard, such as the plus.
    fn sign(keys: &str) -> Option<KeyAccelerator> {
        if accelerator(keys).is_some() { None } else { keys.replace("primary", "CmdOrCtrl").parse().ok() }
    }

    #[cfg(test)]
    #[test]
    fn the_menus_of_the_system_have_the_plus_too() {
        assert!(accelerator("primary+-").is_some() && sign("primary+-").is_none());
        assert!(accelerator("primary++").is_none() && sign("primary++").is_some());
    }

    fn submenu(m: &Menu<usize>, before: &str) -> Option<Submenu> {
        let out = Submenu::new(&m.title, true);
        fill(&m.items, before, &mut |i| out.append(i).ok())?;
        Some(out)
    }

    fn fill(items: &[Item<usize>], before: &str, add: &mut dyn FnMut(&dyn IsMenuItem) -> Option<()>) -> Option<()> {
        for i in items {
            match i {
                // The runtime made a choice with a number of it.
                Item::Does { .. } => {}
                Item::Line => add(&PredefinedMenuItem::separator())?,
                Item::More(m) => add(&submenu(m, before)?)?,
                Item::Choice { label, keys, message, enabled, checked } => {
                    let id = format!("{before}{message}");
                    let sign = keys.as_deref().and_then(sign);
                    let keys = keys.as_deref().and_then(accelerator);
                    if *checked {
                        let item = CheckMenuItem::with_id(id, label, *enabled, true, keys);
                        if sign.is_some() {
                            // Without its keys it is still an item.
                            item.set_key_accelerator(sign).ok();
                        }
                        add(&item)?;
                    } else {
                        let item = MenuItem::with_id(id, label, *enabled, keys);
                        if sign.is_some() {
                            // Without its keys it is still an item.
                            item.set_key_accelerator(sign).ok();
                        }
                        add(&item)?;
                    }
                }
            }
        }
        Some(())
    }

    fn make_tray(name: &str, t: &Tray<usize>) -> Option<TrayIcon> {
        let menu = Bar::new();
        fill(&t.menu.items, "tray-", &mut |i| menu.append(i).ok())?;
        let (small, scale) = if cfg!(target_os = "macos") { super::in_the_bar(&t.icon) } else { (t.icon.at_width(32.0), 1.0) };
        // The system takes colours that alpha hasn't been worked into. Only macOS asks for the scale.
        let icon = Icon::from_rgba_with_scale(small.plain_pixels(), small.width(), small.height(), scale).ok()?;
        let tray = TrayIconBuilder::new().with_id(name).with_tooltip(&t.tooltip).with_menu(Box::new(menu));
        #[cfg(target_os = "macos")]
        if t.shape {
            return tray.with_icon_templated(icon).build().ok();
        }
        tray.with_icon(icon).build().ok()
    }

    /// The app's menus after the one that every Mac app has.
    #[cfg(target_os = "macos")]
    fn mac_bar(name: &str, menus: &[Menu<usize>], own: &AppMenu<usize>) -> Option<Bar> {
        let bar = Bar::new();
        let words = |w: &str| w.replace("{name}", name);
        let first = Submenu::new(name, true);
        let line = || first.append(&PredefinedMenuItem::separator()).ok();
        let about = AboutMetadata { name: Some(name.to_owned()), version: own.version.clone(), ..AboutMetadata::default() };
        first.append(&PredefinedMenuItem::about(Some(&words(&own.about)), Some(about))).ok()?;
        line()?;
        // The runtime has them as the first menu, for systems that have no such menu.
        let menus = if own.items.is_empty() {
            menus
        } else {
            let (items, rest) = menus.split_first()?;
            fill(&items.items, "", &mut |i| first.append(i).ok())?;
            line()?;
            rest
        };
        first.append(&PredefinedMenuItem::services(Some(&words(&own.services)))).ok()?;
        line()?;
        first.append(&PredefinedMenuItem::hide(Some(&words(&own.hide)))).ok()?;
        first.append(&PredefinedMenuItem::hide_others(Some(&words(&own.hide_others)))).ok()?;
        first.append(&PredefinedMenuItem::show_all(Some(&words(&own.show_all)))).ok()?;
        line()?;
        // Ours, so that the app is asked first.
        first.append(&MenuItem::with_id("quit", words(&own.quit), true, accelerator("primary+q"))).ok()?;
        bar.append(&first).ok()?;
        for m in menus {
            bar.append(&submenu(m, "")?).ok()?;
        }
        bar.init_for_nsapp();
        Some(bar)
    }

    /// Says which app its notifications are from, once. Untold, the library asks the person to pick an app from a list.
    #[cfg(target_os = "macos")]
    fn named() -> bool {
        static NAMED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *NAMED.get_or_init(|| {
            let id = objc2_foundation::NSBundle::mainBundle().bundleIdentifier();
            id.is_some_and(|id| notify_rust::set_application(&id.to_string()).is_ok())
        })
    }

    pub(crate) fn notify(app: &str, n: Notice, pressed: impl Fn(u64) + Send + 'static) {
        #[cfg(target_os = "macos")]
        if !named() {
            return eprintln!(
                "everglass: not shown, since macOS doesn't know this app (make it with `everglass bundle` and put it in Applications): {}",
                n.title
            );
        }
        let app = app.to_owned();
        // Some systems take their time, and all of them until the user does something.
        std::thread::spawn(move || {
            let mut notice = notify_rust::Notification::new();
            #[cfg(target_os = "linux")]
            let body = {
                // One that doesn't answer is taken for one that reads markup.
                let markup = notify_rust::get_capabilities().map_or(true, |all| all.iter().any(|c| c == "body-markup"));
                super::as_written(&n.body, markup)
            };
            #[cfg(not(target_os = "linux"))]
            let body = n.body;
            notice.appname(&app).summary(&n.title).body(&body);
            // macOS and Windows make no sound unless one is named. On Linux the system decides, unless it is told not to.
            #[cfg(not(target_os = "linux"))]
            if !n.quiet {
                notice.sound_name("Default");
            }
            #[cfg(target_os = "linux")]
            if n.quiet {
                notice.hint(notify_rust::Hint::SuppressSound(true));
            }
            // On Linux a notification can only be pressed when it says so.
            #[cfg(target_os = "linux")]
            if n.number.is_some() {
                notice.action("default", "");
            }
            let shown = notice.show();
            if let (Ok(shown), Some(number)) = (shown, n.number) {
                let _ = shown.wait_for_response(|what: &notify_rust::NotificationResponse| {
                    if what.is_default_action() {
                        pressed(number);
                    }
                });
            }
        });
    }
}

/// The words of a notification for a Linux desktop, so that it shows them as they are written. Its specification has markup
/// in the body alone, and only where the desktop says that it reads it. The title is always plain.
#[cfg(any(target_os = "linux", test))]
fn as_written(body: &str, markup: bool) -> String {
    if markup { body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { body.to_owned() }
}

#[cfg(test)]
#[test]
fn a_notification_shows_what_is_written() {
    let body = "a < b && c > d, <i>so</i> &lt;";
    assert_eq!(as_written(body, true), "a &lt; b &amp;&amp; c &gt; d, &lt;i&gt;so&lt;/i&gt; &amp;lt;");
    assert_eq!(as_written(body, false), body);
}

/// The picture for the menu bar of macOS, and how many of its pixels are a point: 18 points high like those of other apps,
/// whatever its shape, and sharp on a screen with a scale of 2.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn in_the_bar(icon: &everglass_core::Image) -> (everglass_core::Image, f64) {
    const HIGH: f64 = 18.0;
    let wide = f64::from(icon.width()) / f64::from(icon.height());
    let small = icon.at_width(2.0 * HIGH * wide);
    let scale = f64::from(small.height()) / HIGH;
    (small, scale)
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[test]
fn an_icon_in_the_menu_bar_is_as_high_as_those_beside_it() {
    use everglass_core::Image;
    let of = |width: u32, height: u32| {
        let (small, scale) = in_the_bar(&Image::from_rgba(width, height, vec![255; (width * height * 4) as usize]).unwrap());
        ((small.width(), small.height()), (f64::from(small.width()) / scale, f64::from(small.height()) / scale))
    };
    assert_eq!(of(36, 36), ((36, 36), (18.0, 18.0)), "made for a scale of 2");
    assert_eq!(of(18, 18), ((18, 18), (18.0, 18.0)));
    assert_eq!(of(72, 36), ((72, 36), (36.0, 18.0)), "a wide one keeps its shape");
    assert_eq!(of(18, 36), ((18, 36), (9.0, 18.0)), "and so does a narrow one");
    assert_eq!(of(1024, 1024), ((64, 64), (18.0, 18.0)), "a large one loses no more than it has to");
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(crate) use real::{Desktop, notify};

/// Phones have no menu bar and no tray. Their file pickers and notifications aren't reached yet: a question for files is
/// answered with none.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub(crate) struct Desktop {
    pub asking: bool,
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl Desktop {
    pub fn new(_: EventLoopProxy<Event>) -> Self {
        Self { asking: false }
    }

    pub fn follow(&mut self, _: &str, app: &mut dyn Drive, _: &Window) {
        if app.asked_files().is_some() {
            app.answer_files(Vec::new());
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub(crate) fn notify(_: &str, _: Notice, _: impl Fn(u64)) {}
