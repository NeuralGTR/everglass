//! The shadow of a window that has no frame. On Wayland the window itself has to bring it: eight surfaces beside it, below
//! it, all with parts of one small picture. They aren't part of the window, so the desktop places and snaps it without them.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;

use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use crate::drops::Here;

/// So far it reaches, in logical pixels.
const REACH: i32 = 24;
/// The picture is the shadow of a window of this size. A single pixel would do, but stretched along a window it leaves the
/// most to how a desktop does that.
const MIDDLE: i32 = 64;
const SIDE: i32 = 2 * REACH + MIDDLE;
/// How dark it is right at the window, at its sides.
const DARK: f64 = 0.32;

/// What a desktop has to offer for it.
#[derive(Clone, Debug)]
pub(crate) struct Means {
    pub compositor: WlCompositor,
    pub below: WlSubcompositor,
    pub viewporter: WpViewporter,
    pub pictures: [WlBuffer; 8],
}

/// Black, and how much of it: less with the distance, and more below the window than above it.
fn picture() -> Vec<u8> {
    let pixel = |i: i32| {
        // How far it is from the nearest pixel of the window.
        let away = |n: i32| f64::from((n - REACH).min(0) + (n - REACH - MIDDLE + 1).max(0));
        let (x, y) = (away(i % SIDE), away(i / SIDE));
        let far = x.hypot(y);
        let near = (1.0 - (far - 0.5).max(0.0) / f64::from(REACH)).max(0.0);
        let light = 1.0 + 0.3 * y / far.max(1.0);
        [0, 0, 0, (255.0 * DARK * light * near.powi(3)).round() as u8]
    };
    (0..SIDE * SIDE).flat_map(pixel).collect()
}

/// Puts the picture where the desktop can read it, once, and gives its parts. Each is a buffer of its own: sway 1.9 without a
/// graphics card shows the wrong part of a larger one that is also stretched.
pub(crate) fn share(memory: &WlShm, queue: &QueueHandle<Here>) -> io::Result<[WlBuffer; 8]> {
    let whole = picture();
    // Which parts they are is the same for every window.
    let parts = parts(1, 1);
    let mut bytes = Vec::new();
    let starts = parts.map(|p| {
        let start = bytes.len();
        for y in p.from.1..p.from.1 + p.shows.1 {
            let row = (4 * (y * SIDE + p.from.0)) as usize;
            bytes.extend_from_slice(&whole[row..row + 4 * p.shows.0 as usize]);
        }
        start as i32
    });
    let mut file = File::from(memfd_create("shadow", MemfdFlags::CLOEXEC)?);
    file.write_all(&bytes)?;
    let pool = memory.create_pool(file.as_fd(), bytes.len() as i32, queue, ());
    let pictures = std::array::from_fn(|i| {
        let (w, h) = parts[i].shows;
        pool.create_buffer(starts[i], w, h, 4 * w, Format::Argb8888, queue, ())
    });
    pool.destroy();
    Ok(pictures)
}

/// One of the eight: where it is and how large, and which part of the picture it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    at: (i32, i32),
    size: (i32, i32),
    from: (i32, i32),
    shows: (i32, i32),
}

/// Around a window of this size. The sides go one pixel under it, so that no gap shows where a scale isn't a whole number.
fn parts(wide: i32, tall: i32) -> [Part; 8] {
    // Before, along and behind the window: where, how long, and the same in the picture.
    let line = |long: i32| [(-REACH, REACH, 0, REACH), (0, long, REACH, MIDDLE), (long, REACH, REACH + MIDDLE, REACH)];
    let part = |i: usize, j: usize| {
        let (mut x, mut y) = (line(wide)[i], line(tall)[j]);
        let under = |l: &mut (i32, i32, i32, i32), which| match which {
            0 => (l.1, l.3) = (l.1 + 1, l.3 + 1),
            _ => *l = (l.0 - 1, l.1 + 1, l.2 - 1, l.3 + 1),
        };
        match (i, j) {
            (1, _) => under(&mut y, j),
            (_, 1) => under(&mut x, i),
            _ => {}
        }
        Part { at: (x.0, y.0), size: (x.1, y.1), from: (x.2, y.2), shows: (x.3, y.3) }
    };
    [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)].map(|(i, j)| part(i, j))
}

/// The shadow of one window. It is only to be used on the thread that also closes the window, and to be dropped before.
///
/// It doesn't keep the connection: once [`Drops`](crate::Drops) is gone, it does nothing.
#[derive(Debug)]
pub struct Shadow {
    window: WlSurface,
    means: Means,
    queue: QueueHandle<Here>,
    /// None until it is first shown.
    around: Option<[(WlSurface, WlSubsurface, WpViewport); 8]>,
    /// The size of the window that it is around.
    size: Option<(i32, i32)>,
}

impl Shadow {
    pub(crate) fn new(window: WlSurface, means: Means, queue: QueueHandle<Here>) -> Self {
        Self { window, means, queue, around: None, size: None }
    }

    /// The window, as the number of its `wl_surface`: where that is in memory.
    pub fn surface(&self) -> usize {
        self.window.id().as_ptr() as usize
    }

    /// Goes around a window of this size in logical pixels, or away. It is seen with the window's next frame, and gives
    /// whether one is needed.
    pub fn fit(&mut self, size: Option<(i32, i32)>) -> bool {
        let size = size.filter(|s| s.0 > 0 && s.1 > 0);
        if size == self.size || !self.window.is_alive() {
            return false;
        }
        let was = std::mem::replace(&mut self.size, size);
        let around = self.around.get_or_insert_with(|| std::array::from_fn(|_| beside(&self.window, &self.means, &self.queue)));
        let Some((wide, tall)) = size else {
            for (surface, ..) in around {
                surface.attach(None, 0, 0);
                surface.commit();
            }
            return true;
        };
        for (((surface, place, view), part), picture) in around.iter().zip(parts(wide, tall)).zip(&self.means.pictures) {
            place.set_position(part.at.0, part.at.1);
            view.set_destination(part.size.0, part.size.1);
            if was.is_none() {
                surface.attach(Some(picture), 0, 0);
            }
            surface.damage(0, 0, i32::MAX, i32::MAX);
            surface.commit();
        }
        true
    }
}

/// A surface below the window that no press reaches. What changes in it waits for the window's next frame.
fn beside(window: &WlSurface, means: &Means, queue: &QueueHandle<Here>) -> (WlSurface, WlSubsurface, WpViewport) {
    let surface = means.compositor.create_surface(queue, ());
    let nowhere = means.compositor.create_region(queue, ());
    surface.set_input_region(Some(&nowhere));
    nowhere.destroy();
    let place = means.below.get_subsurface(&surface, window, queue, ());
    place.place_below(window);
    let view = means.viewporter.get_viewport(&surface, queue, ());
    (surface, place, view)
}

impl Drop for Shadow {
    fn drop(&mut self) {
        for (surface, place, view) in self.around.take().into_iter().flatten() {
            view.destroy();
            place.destroy();
            surface.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_go_around_the_window_without_a_gap() {
        for (wide, tall) in [(400, 300), (1, 1), (10, 2000)] {
            let all = parts(wide, tall);
            let covered = |x: i32, y: i32| {
                all.iter().filter(|p| (p.at.0..p.at.0 + p.size.0).contains(&x) && (p.at.1..p.at.1 + p.size.1).contains(&y)).count()
            };
            for y in -REACH - 1..=tall + REACH {
                for x in -REACH - 1..=wide + REACH {
                    let within = |n: i32, long: i32| (-REACH..long + REACH).contains(&n);
                    let window = (0..wide).contains(&x) && (0..tall).contains(&y);
                    let expected = usize::from(within(x, wide) && within(y, tall));
                    assert!(window || covered(x, y) == expected, "{x} {y} around {wide}x{tall}");
                }
            }
            for p in all {
                assert!(p.from.0 >= 0 && p.from.1 >= 0 && p.from.0 + p.shows.0 <= SIDE && p.from.1 + p.shows.1 <= SIDE, "{p:?}");
            }
        }
    }

    #[test]
    fn it_fades_out_and_is_darker_below() {
        let p = picture();
        // From the lower right corner of the window.
        let dark = |x: i32, y: i32| p[(4 * ((y + REACH + MIDDLE - 1) * SIDE + x + REACH + MIDDLE - 1) + 3) as usize];
        assert!(dark(0, 1) > dark(1, 0) && dark(1, 0) > dark(0, -MIDDLE));
        assert!((1..REACH).all(|n| dark(0, n) >= dark(0, n + 1)));
        assert!([dark(0, REACH), dark(REACH, 0), dark(REACH, REACH)].iter().all(|d| *d < 2), "no edge is seen where it ends");
        assert!((0..MIDDLE).all(|n| dark(-n, 1) == dark(0, 1)), "it is the same along a side");
    }
}
