//! The desktop behind a window, seen through the system's own material. Only macOS has it so far.

use winit::window::Window;

/// Whether the user lets windows be seen through.
#[cfg(target_os = "macos")]
pub(crate) fn allowed() -> bool {
    !objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn allowed() -> bool {
    false
}

/// The material below all that the app draws. It is seen where the app draws nothing.
#[cfg(target_os = "macos")]
pub(crate) struct Backdrop {
    view: objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>,
    dark: Option<bool>,
}

#[cfg(target_os = "macos")]
impl Backdrop {
    /// Puts it into a window that was made transparent.
    pub(crate) fn new(window: &Window) -> Option<Self> {
        let main = objc2_foundation::MainThreadMarker::new()?;
        let content = crate::title_bar::system_window(window, main)?.contentView()?;
        Some(Self::below(&content, main))
    }

    fn below(content: &objc2_app_kit::NSView, main: objc2_foundation::MainThreadMarker) -> Self {
        use objc2_app_kit::{NSAutoresizingMaskOptions, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectView};
        let view = NSVisualEffectView::new(main);
        view.setMaterial(NSVisualEffectMaterial::Sidebar);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        view.setFrame(content.bounds());
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        view.setWantsLayer(true);
        content.addSubview_positioned_relativeTo(&view, objc2_app_kit::NSWindowOrderingMode::Below, None);
        // The app isn't drawn in a view of its own but in a layer of the window's, and views are in front of that.
        if let Some(layer) = view.layer() {
            layer.setZPosition(-1.0);
        }
        Self { view, dark: None }
    }

    /// Light or dark as the app is, which may be another than the system.
    pub(crate) fn dress(&mut self, dark: bool) {
        use objc2_app_kit::{NSAppearance, NSAppearanceCustomization};
        if self.dark.replace(dark) != Some(dark) {
            let name = objc2_foundation::NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
            self.view.setAppearance(NSAppearance::appearanceNamed(&name).as_deref());
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct Backdrop;

#[cfg(not(target_os = "macos"))]
impl Backdrop {
    pub(crate) fn new(_: &Window) -> Option<Self> {
        None
    }
    pub(crate) fn dress(&mut self, _: bool) {}
}
