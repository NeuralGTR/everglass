//! A window whose app draws behind its title bar, or in its place: macOS keeps its buttons, and on Windows and Linux
//! Everglass draws them. Phones have no title bar.

use kurbo::{Point, Size};
use winit::window::{ResizeDirection, Window, WindowAttributes};

#[cfg(target_os = "macos")]
pub fn merge(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attributes.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
}

#[cfg(not(target_os = "macos"))]
pub fn merge(attributes: WindowAttributes) -> WindowAttributes {
    // The shadow comes with a frame that is one pixel high, and Windows then animates and snaps it like any other.
    #[cfg(target_os = "windows")]
    let attributes = winit::platform::windows::WindowAttributesExtWindows::with_undecorated_shadow(attributes, true);
    if OURS { attributes.with_decorations(false) } else { attributes }
}

/// Everglass draws the buttons, and the edges are its own too.
pub const OURS: bool = cfg!(any(target_os = "windows", target_os = "linux"));

/// What the buttons that Everglass draws cover at the end of the top edge. As tall as the taller title bars of Windows.
pub fn end(window: &Window, grows: bool) -> Size {
    if OURS && window.fullscreen().is_none() { Size::new(if grows { 138.0 } else { 92.0 }, 48.0) } else { Size::ZERO }
}

/// Where the button for maximizing is, in pixels: left, top, right and bottom. It is the middle one of three, at the
/// end of a window that is `width` pixels wide. Its upper edge makes the window larger, unless it is as large as the screen.
#[cfg(any(target_os = "windows", test))]
pub fn maximize(width: u32, end: Size, maximized: bool, right_to_left: bool, scale: f64) -> [i32; 4] {
    let (one, width) = (end.width / 3.0, f64::from(width) / scale);
    let left = if right_to_left { one } else { width - 2.0 * one };
    let top = if maximized { 0.0 } else { NEAR };
    [left, top, left + one, end.height].map(|n| (n * scale).round() as i32)
}

/// Lets Windows 11 show its layouts on that button.
#[cfg(target_os = "windows")]
pub fn layouts(
    window: &std::sync::Arc<Window>,
    to: winit::event_loop::EventLoopProxy<crate::Event>,
) -> Option<everglass_windows::Layouts<std::sync::Arc<Window>>> {
    let (id, here) = (window.id(), window.clone());
    let origin = move || here.inner_position().ok().map(|p| (p.x, p.y));
    // No one is left to tell when the app is closing.
    everglass_windows::Layouts::new(window.clone(), origin, move |what| drop(to.send_event(crate::Event::OnButton(id, what))))
}

/// So near is on an edge.
const NEAR: f64 = 5.0;

/// Which edge or corner is here, for making a window without a frame larger or smaller.
pub fn edge(at: Point, size: Size) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    /// A corner is easier to find than a point.
    const CORNER: f64 = 14.0;
    let far = Point::new(size.width - at.x, size.height - at.y);
    if at.x.min(at.y).min(far.x).min(far.y) >= NEAR {
        return None;
    }
    let side = |near: f64, far: f64| (near < CORNER, far < CORNER);
    Some(match (side(at.x, far.x), side(at.y, far.y)) {
        ((true, _), (true, _)) => NorthWest,
        ((_, true), (true, _)) => NorthEast,
        ((true, _), (_, true)) => SouthWest,
        ((_, true), (_, true)) => SouthEast,
        ((true, _), _) => West,
        ((_, true), _) => East,
        (_, (true, _)) => North,
        _ => South,
    })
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

/// Holds the system's buttons in the middle of a row as tall as the app says. The system lays them out again after a
/// change of size, of the title or of full screen. As they are held in the layout itself, it has them back in their place
/// before it draws, and no event has to come first.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct Middle {
    held: Vec<[objc2::rc::Retained<objc2_app_kit::NSLayoutConstraint>; 2]>,
    /// How far each is from its side where the system put it, measured once: later they may be where this moved them.
    /// Less than nothing from the right side.
    sides: Vec<f64>,
}

/// How far from the side a button belongs in a row with this middle. The system has them as far from the side as from the
/// top, which fits the round corner, so in a taller row they go in as far as they go down.
#[cfg(any(target_os = "macos", test))]
fn across(side: f64, middle: f64) -> f64 {
    let more = middle - TALL / 2.0;
    if side < 0.0 { side - more } else { side + more }
}

#[cfg(target_os = "macos")]
impl Middle {
    /// `height` is on the screen. None leaves them where the system has them, or takes them back there.
    pub fn follow(&mut self, window: &Window, height: Option<f64>) {
        use objc2_app_kit::NSWindowButton;
        if height.is_none() && self.held.is_empty() {
            return;
        }
        let middle = height.unwrap_or(TALL) / 2.0;
        // One that the system made anew, or put somewhere else, isn't held any more.
        if self.held.len() == 3 && self.held.iter().flatten().all(|c| c.isActive()) {
            for ([side, down], from) in self.held.iter().zip(&self.sides).filter(|(c, _)| c[1].constant() != middle) {
                side.setConstant(across(*from, middle));
                down.setConstant(middle);
            }
            return;
        }
        self.held.drain(..).flatten().for_each(|c| c.setActive(false));
        let Some(w) = objc2_foundation::MainThreadMarker::new().and_then(|main| system_window(window, main)) else { return };
        let all = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
        let [Some(close), Some(small), Some(large)] = all.map(|b| w.standardWindowButton(b)) else { return };
        // What they are all in. It goes along to full screen and back.
        let Some(bar) = close.ancestorSharedWithView(&small) else { return };
        let all = [close, small, large];
        if self.sides.is_empty() {
            let wide = bar.bounds().size.width;
            // Where people read from the right, they are at the right side.
            let from = |x: f64, w: f64| if x > wide / 2.0 { x + w - wide } else { x };
            self.sides = all.iter().map(|b| from(b.frame().origin.x, b.frame().size.width)).collect();
        }
        for (b, from) in all.iter().zip(&self.sides) {
            let to = across(*from, middle);
            let side = if *from < 0.0 {
                b.rightAnchor().constraintEqualToAnchor_constant(&bar.rightAnchor(), to)
            } else {
                b.leftAnchor().constraintEqualToAnchor_constant(&bar.leftAnchor(), to)
            };
            let down = b.centerYAnchor().constraintEqualToAnchor_constant(&bar.topAnchor(), middle);
            b.setTranslatesAutoresizingMaskIntoConstraints(false);
            side.setActive(true);
            down.setActive(true);
            self.held.push([side, down]);
        }
    }
}

/// How tall the title bar of the system's own apps is.
const TALL: f64 = 52.0;

/// What the system's buttons cover. An app can say another height, and [`Drive::set_env`](everglass_core::Drive::set_env) puts it in.
pub fn room(window: &Window) -> Size {
    // In full screen they are away.
    if cfg!(target_os = "macos") && window.fullscreen().is_none() { Size::new(92.0, TALL) } else { Size::ZERO }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_is_told_where_the_button_for_maximizing_is() {
        let end = Size::new(138.0, 48.0);
        assert_eq!(maximize(500, end, false, false, 1.0), [408, 5, 454, 48], "above it is the edge");
        assert_eq!(maximize(1500, end, true, false, 1.5), [1362, 0, 1431, 72]);
        assert_eq!(maximize(500, end, false, true, 1.0), [46, 5, 92, 48], "from right to left all of them are on the left");
    }

    #[test]
    fn the_systems_buttons_are_as_far_from_the_side_as_from_the_top() {
        // 14 large, and 19 from both where the system has them.
        for middle in [TALL / 2.0, 32.0, 20.0] {
            assert_eq!(across(19.0, middle), middle - 7.0);
            assert_eq!(across(-19.0, middle), 7.0 - middle, "from right to left");
        }
    }

    #[test]
    fn the_edges_are_thin_and_the_corners_are_easy_to_find() {
        use ResizeDirection::*;
        let at = |x: f64, y: f64| edge(Point::new(x, y), Size::new(400.0, 300.0));
        assert_eq!(
            [at(2.0, 150.0), at(398.0, 150.0), at(200.0, 2.0), at(200.0, 298.0)],
            [Some(West), Some(East), Some(North), Some(South)]
        );
        assert_eq!(
            [at(2.0, 10.0), at(390.0, 2.0), at(10.0, 298.0), at(398.0, 290.0)],
            [Some(NorthWest), Some(NorthEast), Some(SouthWest), Some(SouthEast)]
        );
        assert_eq!([at(200.0, 150.0), at(6.0, 6.0), at(200.0, 20.0)], [None; 3], "a button in the corner can still be pressed");
    }
}
