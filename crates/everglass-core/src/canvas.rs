use kurbo::Rect;
use peniko::{Color, FontData};

/// Who a picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    /// The person at the screen.
    Screen,
    /// An agent, a test or a bug report: anything marked [`secret`](crate::El::secret) is covered.
    Shared,
}

pub struct GlyphRun<'a> {
    pub font: &'a FontData,
    pub size: f32,
    pub coords: &'a [i16],
    /// Slant a font without an italic, in degrees.
    pub skew: Option<f32>,
    /// Thicken a font without a bold.
    pub embolden: bool,
    pub color: Color,
    /// Glyph id, x and y of its origin, in window coordinates.
    pub glyphs: &'a [(u32, f32, f32)],
}

/// Where a [`Runtime`](crate::Runtime) paints. Coordinates are logical pixels; the canvas applies the scale.
pub trait Canvas {
    fn fill(&mut self, rect: Rect, radius: f64, color: Color);
    fn stroke(&mut self, rect: Rect, radius: f64, width: f64, color: Color);
    fn shadow(&mut self, rect: Rect, radius: f64, blur: f64, color: Color);
    fn glyphs(&mut self, run: GlyphRun<'_>);
    fn push_clip(&mut self, rect: Rect, radius: f64);
    fn pop_clip(&mut self);
    fn push_opacity(&mut self, opacity: f32);
    fn pop_opacity(&mut self);
}
