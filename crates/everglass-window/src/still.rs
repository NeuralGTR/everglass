//! Whether the user asked their system for less motion.

use std::sync::atomic::{AtomicBool, Ordering};

use winit::event_loop::EventLoopProxy;

use crate::Event;

static STILL: AtomicBool = AtomicBool::new(false);

/// What the system said last.
pub(crate) fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

/// Asks once more. The user changes it in another window, so this is done when they come back to one of the app's.
pub(crate) fn ask() {
    #[cfg(target_os = "macos")]
    let now = Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion());
    #[cfg(target_os = "ios")]
    let now = Some(objc2_ui_kit::UIAccessibilityIsReduceMotionEnabled());
    #[cfg(target_os = "windows")]
    let now = windows::UI::ViewManagement::UISettings::new().and_then(|s| s.AnimationsEnabled()).ok().map(|moves| !moves);
    // Linux tells by itself, and on Android safe Rust can't ask.
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
    let now: Option<bool> = None;
    if let Some(now) = now {
        STILL.store(now, Ordering::Relaxed);
    }
}

/// Asks for the first time, and listens where the system tells of a change.
pub(crate) fn listen(to: &EventLoopProxy<Event>) {
    ask();
    #[cfg(target_os = "linux")]
    {
        let to = to.clone();
        // A desktop that doesn't answer mustn't hold up the window.
        std::thread::spawn(move || zbus::block_on(desktop::listen(&to)));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = to;
}

/// The settings that desktops share over D-Bus.
#[cfg(target_os = "linux")]
mod desktop {
    use std::future::poll_fn;
    use std::pin::pin;

    use zbus::export::futures_core::Stream as _;
    use zbus::{Connection, Proxy};
    use zbus::{OwnedVariant, Variant};

    use super::*;

    /// The one that all may use, then those of GNOME and KDE.
    const KEYS: [(&str, &str); 3] = [
        ("org.freedesktop.appearance", "reduced-motion"),
        ("org.gnome.desktop.interface", "enable-animations"),
        ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
    ];

    /// Without such a desktop there is nothing to hear, and that is no error.
    pub(super) async fn listen(to: &EventLoopProxy<Event>) -> Option<()> {
        let bus = Connection::session().await.ok()?;
        let (name, path) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
        let settings = Proxy::new(&bus, name, path, "org.freedesktop.portal.Settings").await.ok()?;
        // Listening comes first, so that no change is lost in between.
        let mut changes = pin!(settings.receive_signal("SettingChanged").await.ok()?);
        loop {
            let mut now = false;
            for key in &KEYS {
                now |= settings.call::<_, _, OwnedVariant>("Read", key).await.is_ok_and(|v| means_still(&v));
            }
            if STILL.swap(now, Ordering::Relaxed) != now {
                to.send_event(Event::Still).ok()?;
            }
            poll_fn(|cx| changes.as_mut().poll_next(cx)).await?;
        }
    }

    /// 1 for the first, false for the second, no time at all for the third. Some come wrapped twice.
    pub(super) fn means_still(v: &Variant<'_>) -> bool {
        match v {
            Variant::Variant(v) => means_still(v),
            Variant::U32(n) => *n == 1,
            Variant::Bool(moves) => !moves,
            Variant::Str(s) => s.parse() == Ok(0.0),
            _ => false,
        }
    }

    #[test]
    fn what_desktops_say_is_understood() {
        for (v, still) in [
            (Variant::U32(1), true),
            (Variant::U32(0), false),
            (Variant::Variant(Box::new(Variant::Bool(false))), true),
            (Variant::Bool(true), false),
            (Variant::from("0"), true),
            (Variant::from("0.5"), false),
        ] {
            assert_eq!(means_still(&v), still, "{v:?}");
        }
    }
}
