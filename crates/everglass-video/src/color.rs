//! From the brightness and two colors that a video has to red, green and blue.

use everglass_core::Image;
use rust_h264::decoder::{ChromaFormat, Frame};
use rust_h264::nal::SpsInfo;

/// How a video means its numbers.
#[derive(Clone, Copy)]
pub struct Colors {
    /// Parts of 65536.
    bright: i32,
    red: i32,
    green: (i32, i32),
    blue: i32,
    black: i32,
}

impl Colors {
    pub fn new(info: Option<&SpsInfo>) -> Self {
        let (matrix, full, height) = info.map_or((2, false, 0), |i| (i.matrix, i.full_range, i.height));
        let (kr, kb) = match matrix {
            1 => (0.2126, 0.0722),
            5 | 6 => (0.299, 0.114),
            9 => (0.2627, 0.0593),
            // It doesn't say: large ones are nearly always made as television in high definition is.
            _ if height >= 720 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        let (bright, color, black) = if full { (1.0, 1.0, 0) } else { (255.0 / 219.0, 255.0 / 224.0, 16) };
        let fixed = |v: f64| (v * 65536.0).round() as i32;
        let kg = 1.0 - kr - kb;
        Self {
            bright: fixed(bright),
            red: fixed(2.0 * (1.0 - kr) * color),
            green: (fixed(2.0 * (1.0 - kb) * kb / kg * color), fixed(2.0 * (1.0 - kr) * kr / kg * color)),
            blue: fixed(2.0 * (1.0 - kb) * color),
            black,
        }
    }

    /// The picture, turned to the right so many times.
    pub fn image(self, f: &Frame, turns: u8) -> Option<Image> {
        let (w, h) = (f.width as usize, f.height as usize);
        let deep = f.bytes_per_sample() == 2;
        let (y, u, v) = if deep { (&*narrow(&f.y), &*narrow(&f.u), &*narrow(&f.v)) } else { (&*f.y, &*f.u, &*f.v) };
        let half = f.chroma_width() as usize;
        let lines = if f.chroma_format == ChromaFormat::Yuv422 { 1 } else { 2 };
        if w == 0 || h == 0 || half == 0 || y.len() < w * h || u.len() < half * h.div_ceil(lines) || v.len() < u.len() {
            return None;
        }
        let mut out = vec![255; w * h * 4];
        for (row, line) in out.chunks_exact_mut(w * 4).enumerate() {
            let y = &y[row * w..(row + 1) * w];
            let c = row / lines * half;
            let (u, v) = (&u[c..c + half], &v[c..c + half]);
            for ((two, y), (u, v)) in line.chunks_mut(8).zip(y.chunks(2)).zip(u.iter().zip(v)) {
                let (u, v) = (i32::from(*u) - 128, i32::from(*v) - 128);
                let (r, g, b) = (self.red * v, self.green.0 * u + self.green.1 * v, self.blue * u);
                for (p, y) in two.as_chunks_mut::<4>().0.iter_mut().zip(y) {
                    let y = (i32::from(*y) - self.black) * self.bright + 32768;
                    let one = |c: i32| (c >> 16).clamp(0, 255) as u8;
                    (p[0], p[1], p[2]) = (one(y + r), one(y - g), one(y + b));
                }
            }
        }
        let (w, h, out) = turned(w, h, out, turns);
        Image::brief(u32::try_from(w).ok()?, u32::try_from(h).ok()?, out)
    }
}

/// Eight of ten bits.
fn narrow(plane: &[u8]) -> Vec<u8> {
    plane.as_chunks::<2>().0.iter().map(|p| (u16::from_le_bytes(*p) >> 2) as u8).collect()
}

fn turned(w: usize, h: usize, pixels: Vec<u8>, turns: u8) -> (usize, usize, Vec<u8>) {
    let from = pixels.as_chunks::<4>().0;
    let pick = |w: usize, h: usize, at: &dyn Fn(usize, usize) -> usize| {
        let mut out = Vec::with_capacity(w * h * 4);
        (0..h).for_each(|y| (0..w).for_each(|x| out.extend(from[at(x, y)])));
        (w, h, out)
    };
    match turns {
        1 => pick(h, w, &|x, y| (h - 1 - x) * w + y),
        2 => pick(w, h, &|x, y| (h - 1 - y) * w + (w - 1 - x)),
        3 => pick(h, w, &|x, y| x * w + (w - 1 - y)),
        _ => (w, h, pixels),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_turned_to_the_right() {
        // a b c
        // d e f
        let p: Vec<u8> = (0..6).flat_map(|n| [n; 4]).collect();
        let read = |t| {
            let (w, h, out) = turned(3, 2, p.clone(), t);
            (w, h, out.iter().step_by(4).copied().collect::<Vec<_>>())
        };
        assert_eq!(read(1), (2, 3, vec![3, 0, 4, 1, 5, 2]));
        assert_eq!(read(2), (3, 2, vec![5, 4, 3, 2, 1, 0]));
        assert_eq!(read(3), (2, 3, vec![2, 5, 1, 4, 0, 3]));
    }

    #[test]
    fn black_white_and_red_are_that() {
        let one = |y, u, v| {
            let f = Frame {
                width: 2,
                height: 2,
                y: vec![y; 4],
                u: vec![u],
                v: vec![v],
                pic_order_cnt: 0,
                chroma_format: ChromaFormat::Yuv420,
                bit_depth: 8,
            };
            Colors::new(None).image(&f, 0).unwrap().pixels()[..4].to_vec()
        };
        assert_eq!(one(16, 128, 128), [0, 0, 0, 255]);
        assert_eq!(one(235, 128, 128), [255, 255, 255, 255]);
        let red = one(81, 90, 240);
        assert!(red[0] > 250 && red[1] < 5 && red[2] < 5, "{red:?}");
    }
}
