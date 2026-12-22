use std::io::Cursor;
use std::sync::Arc;

use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, ImageDecoder, ImageFormat};

use crate::image::{Image, LARGEST};

/// A picture that moves: a GIF, WebP or PNG with several frames. Cheap to clone. Show it with [`film`](crate::film).
#[derive(Clone, Debug, PartialEq)]
pub struct Film(Arc<Frames>);

#[derive(Debug, PartialEq)]
struct Frames {
    /// Each with when it ends, in seconds from the start.
    all: Vec<(Image, f64)>,
}

/// More pixels than this in all frames together aren't taken: a small file can hold very many.
const MOST: u64 = 64 << 20;

impl Film {
    /// Reads all frames. Slow for large ones: do it in [`Cx::spawn`](crate::Cx::spawn). A picture that stands still is a
    /// film of one frame.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let said = |e: image::ImageError| e.to_string();
        let file = Cursor::new(bytes);
        let (size, frames) = match image::guess_format(bytes).map_err(said)? {
            ImageFormat::Gif => {
                let d = GifDecoder::new(file).map_err(said)?;
                (d.dimensions(), d.into_frames())
            }
            ImageFormat::WebP => {
                let d = WebPDecoder::new(file).map_err(said)?;
                if !d.has_animation() {
                    return Self::still(bytes);
                }
                (d.dimensions(), d.into_frames())
            }
            ImageFormat::Png => {
                let d = PngDecoder::new(file).map_err(said)?;
                if !d.is_apng().map_err(said)? {
                    return Self::still(bytes);
                }
                (d.dimensions(), d.apng().map_err(said)?.into_frames())
            }
            _ => return Self::still(bytes),
        };
        if size.0 > LARGEST || size.1 > LARGEST {
            return Err("The picture is too large.".into());
        }
        let (mut all, mut end, mut pixels) = (Vec::new(), 0.0, 0);
        for f in frames {
            let f = f.map_err(said)?;
            pixels += u64::from(size.0) * u64::from(size.1);
            if pixels > MOST {
                return Err("The picture has too many frames for its size.".into());
            }
            let (num, den) = f.delay().numer_denom_ms();
            let shown = f64::from(num) / f64::from(den.max(1)) / 1000.0;
            // As browsers do: files that say nothing, or less than any screen can show, mean a tenth of a second.
            end += if shown < 0.015 { 0.1 } else { shown };
            let rgba = f.into_buffer();
            let (w, h) = rgba.dimensions();
            all.push((Image::from_rgba(w, h, rgba.into_raw()).ok_or("A frame is empty.")?, end));
        }
        if all.is_empty() { Err("The picture is empty.".into()) } else { Ok(Self(Arc::new(Frames { all }))) }
    }

    /// From pictures the app has, each with how many seconds it is shown. None without any.
    pub fn from_frames(frames: impl IntoIterator<Item = (Image, f64)>) -> Option<Self> {
        let mut end = 0.0;
        let all: Vec<_> = frames
            .into_iter()
            .map(|(i, shown)| {
                end += shown.max(0.001);
                (i, end)
            })
            .collect();
        (!all.is_empty()).then(|| Self(Arc::new(Frames { all })))
    }

    fn still(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self(Arc::new(Frames { all: vec![(Image::decode(bytes)?, 1.0)] })))
    }

    /// How long it is before it starts over, in seconds.
    pub fn seconds(&self) -> f64 {
        self.0.all.last().map_or(0.0, |f| f.1)
    }

    /// The frame shown so many seconds after it began. It starts over at its end.
    pub fn at(&self, seconds: f64) -> &Image {
        &self.0.all[self.nth(seconds)].0
    }

    pub(crate) fn nth(&self, seconds: f64) -> usize {
        let t = seconds.rem_euclid(self.seconds().max(0.001));
        self.0.all.iter().position(|f| t < f.1).unwrap_or_default()
    }

    /// How long until the next frame; none when there is only one.
    pub(crate) fn next(&self, seconds: f64) -> Option<f64> {
        (self.0.all.len() > 1).then(|| self.0.all[self.nth(seconds)].1 - seconds.rem_euclid(self.seconds()))
    }
}
