use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A picture an app shows. Cheap to clone: keep it in the app's state, not in the view.
#[derive(Clone)]
pub struct Image(Arc<Data>);

/// A picture in memory that the graphics card has as well. It mustn't change any more.
pub trait Shared: std::any::Any + Send + Sync {
    /// Its width and height in pixels.
    fn size(&self) -> (u32, u32);
    /// Its pixels as rows of red, green, blue and alpha bytes. None when they can't be read.
    fn pixels(&self) -> Option<Vec<u8>>;
}

struct Data {
    id: u64,
    width: u32,
    height: u32,
    /// Red, green, blue and alpha, already multiplied by alpha.
    pixels: OnceLock<Arc<Vec<u8>>>,
    /// Where they are, until someone needs them here.
    shared: Option<Arc<dyn Shared>>,
    clear: bool,
    /// Shown for a moment only, like one of a video.
    brief: bool,
    /// Half its size, and half of that: what is drawn when it is shown small, so it doesn't shimmer.
    half: Mutex<Option<Image>>,
    /// What it is drawn from, for one made of shapes.
    #[cfg(feature = "svg")]
    shapes: Option<Shapes>,
}

/// The shapes of an SVG, and it drawn in the sizes it was shown in.
#[cfg(feature = "svg")]
struct Shapes {
    tree: resvg::usvg::Tree,
    drawn: Mutex<std::collections::HashMap<u32, Image>>,
}

impl PartialEq for Image {
    fn eq(&self, o: &Self) -> bool {
        self.0.id == o.0.id
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image {} {}x{}", self.0.id, self.0.width, self.0.height)
    }
}

/// The widest and tallest picture that is taken.
pub const LARGEST: u32 = 8192;

impl Image {
    /// From rows of red, green, blue and alpha bytes. None when the size and the bytes don't match.
    pub fn from_rgba(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<Self> {
        let right = width > 0 && height > 0 && width <= LARGEST && height <= LARGEST;
        if !right || pixels.len() != width as usize * height as usize * 4 {
            return None;
        }
        let mut clear = false;
        for p in pixels.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            if a < 255 {
                clear = true;
                for c in &mut p[..3] {
                    *c = ((u16::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
        Some(Self::ready(width, height, pixels, clear, false))
    }

    /// The same for one of many that follow each other quickly, as in a video: nothing is kept for showing it again, and every
    /// alpha byte has to be 255.
    pub fn brief(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let right = width > 0 && height > 0 && width <= LARGEST && height <= LARGEST;
        (right && pixels.len() == width as usize * height as usize * 4).then(|| Self::ready(width, height, pixels, false, true))
    }

    /// The same for one in shared memory. What is in its alpha bytes doesn't matter: nothing shines through.
    pub fn shared(from: Arc<dyn Shared>) -> Option<Self> {
        let (width, height) = from.size();
        let right = width > 0 && height > 0 && width <= LARGEST && height <= LARGEST;
        right.then(|| Self::with(width, height, OnceLock::new(), Some(from), false, true))
    }

    /// The shared memory it is in, for renderers that can draw from it.
    pub fn is_shared(&self) -> Option<&Arc<dyn Shared>> {
        self.0.shared.as_ref()
    }

    /// Whether it was made with [`brief`](Self::brief) or [`shared`](Self::shared).
    pub fn is_brief(&self) -> bool {
        self.0.brief
    }

    fn ready(width: u32, height: u32, pixels: Vec<u8>, clear: bool, brief: bool) -> Self {
        Self::with(width, height, Arc::new(pixels).into(), None, clear, brief)
    }

    fn with(width: u32, height: u32, pixels: OnceLock<Arc<Vec<u8>>>, shared: Option<Arc<dyn Shared>>, clear: bool, brief: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(Arc::new(Data {
            id,
            width,
            height,
            pixels,
            shared,
            clear,
            brief,
            half: Mutex::new(None),
            #[cfg(feature = "svg")]
            shapes: None,
        }))
    }

    /// Reads a PNG, JPEG, WebP or GIF (its first picture). Slow for large ones: do it in [`Cx::spawn`](crate::Cx::spawn).
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(LARGEST);
        limits.max_image_height = Some(LARGEST);
        reader.limits(limits);
        let rgba = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
        let (w, h) = rgba.dimensions();
        Self::from_rgba(w, h, rgba.into_raw()).ok_or_else(|| "The picture is empty.".into())
    }

    /// Reads an SVG file. It is drawn anew for each size it is shown in, so it is always sharp. Words in it aren't drawn, and
    /// nothing that it refers to is loaded: turn words into shapes before saving it.
    #[cfg(feature = "svg")]
    pub fn svg(bytes: &[u8]) -> Result<Self, String> {
        use resvg::usvg::{ImageHrefResolver, Options, Resolvers, Tree};
        let nothing = ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..ImageHrefResolver::default() };
        let tree = Tree::from_data(bytes, &Options::default(), &Resolvers { image_href: nothing }).map_err(|e| e.to_string())?;
        let own = tree.size().width().ceil().clamp(1.0, 4096.0) as u32;
        let first = Self::draw(&tree, own).ok_or("The picture is empty or too large.")?;
        let d = &first.0;
        let (id, width, height, pixels, clear) = (d.id, d.width, d.height, d.pixels.clone(), d.clear);
        let drawn = Mutex::new([(own, first.clone())].into());
        Ok(Self(Arc::new(Data {
            id,
            width,
            height,
            pixels,
            shared: None,
            clear,
            brief: false,
            half: Mutex::new(None),
            shapes: Some(Shapes { tree, drawn }),
        })))
    }

    #[cfg(feature = "svg")]
    fn draw(tree: &resvg::usvg::Tree, width: u32) -> Option<Self> {
        let by = width as f32 / tree.size().width();
        let height = (tree.size().height() * by).ceil();
        if !(1.0..=LARGEST as f32).contains(&height) {
            return None;
        }
        let mut to = resvg::tiny_skia::Pixmap::new(width, height as u32)?;
        resvg::render(tree, resvg::tiny_skia::Transform::from_scale(by, by), &mut to.as_mut());
        let pixels = to.take();
        let clear = pixels.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
        Some(Self::ready(width, height as u32, pixels, clear, false))
    }

    /// Its width in pixels.
    pub fn width(&self) -> u32 {
        self.0.width
    }
    /// Its height in pixels.
    pub fn height(&self) -> u32 {
        self.0.height
    }
    /// The same for as long as the picture is, for renderers that keep a copy.
    pub fn id(&self) -> u64 {
        self.0.id
    }
    /// Premultiplied pixels.
    pub fn pixels(&self) -> &Arc<Vec<u8>> {
        self.0.pixels.get_or_init(|| {
            let long = self.0.width as usize * self.0.height as usize * 4;
            // One that can't be read is black.
            let read = self.0.shared.as_ref().and_then(|s| s.pixels()).filter(|p| p.len() == long);
            let mut pixels = read.unwrap_or_else(|| vec![0; long]);
            pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            Arc::new(pixels)
        })
    }
    /// Its pixels as red, green, blue and alpha that hasn't been worked into them, as most file formats and systems take them.
    pub fn plain_pixels(&self) -> Vec<u8> {
        let full = |c: u8, a: u8| if a == 0 { 0 } else { (u16::from(c) * 255 / u16::from(a)).min(255) as u8 };
        self.pixels().as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [full(*r, *a), full(*g, *a), full(*b, *a), *a]).collect()
    }
    /// Whether anything behind it can be seen through it.
    pub fn has_clear_parts(&self) -> bool {
        self.0.clear
    }

    /// This picture, or a smaller copy that is still sharp at `width` physical pixels.
    pub fn at_width(&self, width: f64) -> Image {
        #[cfg(feature = "svg")]
        if let Some(s) = &self.0.shapes {
            let width = width.ceil().clamp(1.0, 4096.0) as u32;
            let mut drawn = s.drawn.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = drawn.get(&width) {
                return i.clone();
            }
            // Many sizes are only gone through while a window is made larger or smaller.
            if drawn.len() > 32 {
                drawn.clear();
            }
            if let Some(i) = Self::draw(&s.tree, width) {
                drawn.insert(width, i.clone());
                return i;
            }
        }
        let mut at = self.clone();
        while !self.0.brief && f64::from(at.0.width) >= width * 2.0 && at.0.width >= 2 && at.0.height >= 2 {
            let half = at.0.half.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| at.halved()).clone();
            at = half;
        }
        at
    }

    fn halved(&self) -> Image {
        let (w, h) = (self.0.width as usize, self.0.height as usize);
        let (hw, hh) = (w / 2, h / 2);
        let from = self.pixels();
        let mut out = Vec::with_capacity(hw * hh * 4);
        for y in 0..hh {
            for x in 0..hw {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| u32::from(from[((y * 2 + dy) * w + x * 2 + dx) * 4 + c]);
                    out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        Self::ready(hw as u32, hh as u32, out, self.0.clear, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_checked_and_made_smaller() {
        assert!(Image::from_rgba(2, 2, vec![0; 15]).is_none());
        assert!(Image::from_rgba(0, 0, vec![]).is_none());
        assert!(Image::decode(b"not a picture").is_err());
        let i = Image::from_rgba(8, 8, [255, 0, 0, 128].repeat(64)).unwrap();
        assert_eq!(&i.pixels()[..4], &[128, 0, 0, 128]);
        let small = i.at_width(3.0);
        assert_eq!((small.width(), &small.pixels()[..4]), (4, &[128, 0, 0, 128][..]));
        assert_eq!(small, i.at_width(3.0));
    }
}
