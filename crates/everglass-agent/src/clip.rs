//! A moving picture of what steps do.

use std::io::Cursor;

use everglass_core::Point;
use everglass_paint::Picture;

/// Pictures in a second.
const RATE: f64 = 20.0;
/// How long the screen stands still after a step, so that a person can follow.
const REST: f64 = 0.7;

/// The pictures so far, each with how many 20ths of a second it is shown.
#[derive(Default)]
pub(crate) struct Clip {
    frames: Vec<(Picture, u16)>,
    next: f64,
}

impl Clip {
    /// Whether it is time for another picture.
    pub fn due(&self, now: f64) -> bool {
        // Each window has a clock of its own, so the next one can be behind.
        now + 1e-9 >= self.next || now < self.next - 1.0 / RATE
    }

    pub fn add(&mut self, now: f64, mut p: Picture, pointer: Option<Point>, scale: f64) {
        if let Some(at) = pointer {
            mark(&mut p, at, scale);
        }
        self.next = now + 1.0 / RATE;
        match self.frames.last_mut().filter(|(last, _)| same(last, &p)) {
            Some((_, shown)) => *shown = shown.saturating_add(1),
            None => self.frames.push((p, 1)),
        }
    }

    pub fn rest(&mut self) {
        if let Some((_, shown)) = self.frames.last_mut() {
            *shown = shown.saturating_add((REST * RATE) as u16);
        }
    }

    /// The bytes of a PNG that moves. A program that only knows still ones shows the first picture.
    pub fn bytes(&self) -> Vec<u8> {
        let size = |of: fn(&Picture) -> u16| self.frames.iter().map(|f| u32::from(of(&f.0))).max().unwrap_or(1);
        let (w, h) = (size(|p| p.width), size(|p| p.height));
        let mut out = Cursor::new(Vec::new());
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        let write = move || -> Result<(), png::EncodingError> {
            e.set_animated(self.frames.len() as u32, 0)?;
            let mut to = e.write_header()?;
            // What is on the clip now. The window can have another size later, so it is as large as the largest.
            let mut now = vec![0; (w * h * 4) as usize];
            for (i, (p, shown)) in self.frames.iter().enumerate() {
                let wide = usize::from(p.width) * 4;
                let mut all = vec![0; now.len()];
                for (to, from) in all.chunks_exact_mut(w as usize * 4).zip(p.rgba.chunks_exact(wide)) {
                    to[..wide].copy_from_slice(from);
                }
                // Only the part that changed is written.
                let part = if i == 0 { [0, 0, w, h] } else { changed(&now, &all, w) };
                let [x, y, width, height] = part;
                to.reset_frame_position()?;
                to.set_frame_dimension(width, height)?;
                to.set_frame_position(x, y)?;
                to.set_frame_delay(*shown, RATE as u16)?;
                let rows = all.chunks_exact(w as usize * 4).skip(y as usize).take(height as usize);
                let piece: Vec<u8> = rows.flat_map(|r| &r[x as usize * 4..(x + width) as usize * 4]).copied().collect();
                to.write_image_data(&piece)?;
                now = all;
            }
            to.finish()
        };
        // Writing to memory with the sizes they were made with doesn't fail.
        write().expect("pictures of the sizes they say");
        out.into_inner()
    }
}

fn same(a: &Picture, b: &Picture) -> bool {
    (a.width, a.height) == (b.width, b.height) && a.rgba == b.rgba
}

/// The box around every pixel that differs: x, y, width and height. Never empty.
fn changed(a: &[u8], b: &[u8], w: u32) -> [u32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (w, u32::MAX, 0, 0);
    let row = w as usize * 4;
    for (y, (a, b)) in a.chunks_exact(row).zip(b.chunks_exact(row)).enumerate().filter(|(_, (a, b))| a != b) {
        let differs = |x: &usize| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4];
        let (first, last) = ((0..w as usize).find(differs), (0..w as usize).rfind(differs));
        (x0, x1) = (x0.min(first.unwrap_or(0) as u32), x1.max(last.unwrap_or(0) as u32 + 1));
        (y0, y1) = (y0.min(y as u32), y as u32 + 1);
    }
    if y0 == u32::MAX { [0, 0, 1, 1] } else { [x0, y0, x1 - x0, y1 - y0] }
}

/// Draws where the pointer is: a ring that is seen on light and dark.
fn mark(p: &mut Picture, at: Point, scale: f64) {
    let (at, r) = (at.to_vec2() * scale, 9.0 * scale);
    let range = |v: f64, most: u16| ((v - r - 1.0).max(0.0) as usize)..((v + r + 2.0).clamp(0.0, f64::from(most)) as usize);
    for y in range(at.y, p.height) {
        for x in range(at.x, p.width) {
            let d = (x as f64 + 0.5 - at.x).hypot(y as f64 + 0.5 - at.y);
            let (color, part) =
                if d > r { (255.0, (r + 1.0 - d).clamp(0.0, 1.0)) } else { (0.0, if d > r - 1.5 * scale { 0.8 } else { 0.2 }) };
            let i = (y * usize::from(p.width) + x) * 4;
            for v in &mut p.rgba[i..i + 3] {
                *v = (f64::from(*v) * (1.0 - part) + color * part) as u8;
            }
        }
    }
}
