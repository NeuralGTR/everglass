//! A window whose app draws behind its title bar. Only macOS has it so far; elsewhere the title bar stays.

use kurbo::{Point, Size};
use winit::window::{Window, WindowAttributes};

#[cfg(target_os = "macos")]
pub fn merge(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attributes.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
}

#[cfg(not(target_os = "macos"))]
pub fn merge(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(target_os = "macos")]
pub(crate) fn system_window(
    window: &Window,
    main: objc2_foundation::MainThreadMarker,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    // Its id is where it is in memory.
    let id = u64::from(window.id());
    let all = objc2_app_kit::NSApplication::sharedApplication(main).windows();
    all.iter().find(|w| std::ptr::from_ref::<objc2_app_kit::NSWindow>(w) as u64 == id)
}

/// Where the mouse is in the window, also while another app drags something over it and tells nothing. None where the
/// system isn't asked.
#[cfg(target_os = "macos")]
pub fn mouse(window: &Window, zoom: f64) -> Option<Point> {
    let w = system_window(window, objc2_foundation::MainThreadMarker::new()?)?;
    // It counts up from the bottom.
    let (at, tall) = (w.mouseLocationOutsideOfEventStream(), window.inner_size().to_logical::<f64>(window.scale_factor()).height);
    Some(Point::new(at.x / zoom, (tall - at.y) / zoom))
}

#[cfg(not(target_os = "macos"))]
pub fn mouse(_: &Window, _: f64) -> Option<Point> {
    None
}

/// An empty toolbar makes the title bar as tall as the apps of the system have it, with the buttons in its middle.
#[cfg(target_os = "macos")]
pub fn center_buttons(window: &Window) {
    use objc2_app_kit::{NSTitlebarSeparatorStyle, NSToolbar, NSWindowToolbarStyle};
    let Some(main) = objc2_foundation::MainThreadMarker::new() else { return };
    if let Some(w) = system_window(window, main) {
        w.setToolbar(Some(&NSToolbar::new(main)));
        w.setToolbarStyle(NSWindowToolbarStyle::Unified);
        w.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn center_buttons(_: &Window) {}

/// What the system's buttons cover.
pub fn room(window: &Window) -> Size {
    // In full screen they are away.
    if cfg!(target_os = "macos") && window.fullscreen().is_none() { Size::new(92.0, 52.0) } else { Size::ZERO }
}
