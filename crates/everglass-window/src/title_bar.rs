//! A window whose app draws behind its title bar. Only macOS has it so far; elsewhere the title bar stays.

use kurbo::Size;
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

/// An empty toolbar makes the title bar as tall as the apps of the system have it, with the buttons in its middle.
#[cfg(target_os = "macos")]
pub fn center_buttons(window: &Window) {
    use objc2_app_kit::{NSApplication, NSTitlebarSeparatorStyle, NSToolbar, NSWindow, NSWindowToolbarStyle};
    let Some(main) = objc2_foundation::MainThreadMarker::new() else { return };
    // Its id is where it is in memory.
    let id = u64::from(window.id());
    let all = NSApplication::sharedApplication(main).windows();
    if let Some(w) = all.iter().find(|w| std::ptr::from_ref::<NSWindow>(w) as u64 == id) {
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
