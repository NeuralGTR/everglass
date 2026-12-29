use std::borrow::Cow;
use std::sync::Arc;

use kurbo::{Affine, Point, Rect, RoundedRectRadii, Shape, Size, Vec2};
use peniko::Color;

use crate::draw::{Drawing, Op, Paint, Words};
use crate::el::{Align, Span};
use crate::image::Image;
use crate::text::{Ask, TextEngine};
use crate::theme::Theme;

/// Draws what is in a [`canvas`](crate::canvas). Places are in logical pixels from its upper left corner.
pub struct Pen<'a> {
    pub(crate) out: &'a mut Drawing,
    pub(crate) text: &'a mut TextEngine,
    /// How large the canvas is, without its padding and border.
    pub size: Size,
    /// The colours of the app.
    pub theme: Theme,
    /// The colour of the words where it is.
    pub color: Color,
    /// The user's text size. [`words`](Self::words) follows it by itself.
    pub text_scale: f32,
    /// Reading starts on the right.
    pub right_to_left: bool,
    /// Seconds on the app's clock.
    pub now: f64,
    pub(crate) at: Vec2,
    pub(crate) weight: f32,
}

impl Pen<'_> {
    /// Fills a shape: a [`Rect`], a circle, any path from [`kurbo`](crate::kurbo).
    pub fn fill(&mut self, shape: &impl Shape, color: Color) {
        self.path(shape, None, color);
    }
    /// Draws along the edge of a shape, or a line, this wide.
    pub fn stroke(&mut self, shape: &impl Shape, width: f64, color: Color) {
        self.path(shape, Some(width), color);
    }
    fn path(&mut self, shape: &impl Shape, width: Option<f64>, color: Color) {
        self.out.push(Op::Path { path: Arc::new(shape.to_path(0.05)), to: Affine::translate(self.at), width, color });
    }
    /// Fills a box with round corners.
    pub fn fill_box(&mut self, rect: Rect, radius: impl Into<RoundedRectRadii>, paint: Paint) {
        self.out.push(Op::Fill { rect: rect + self.at, radius: radius.into(), paint });
    }
    /// Draws a picture into this box, stretched to fit.
    pub fn image(&mut self, image: &Image, rect: Rect) {
        self.out.push(Op::Image { image: image.clone(), rect: rect + self.at, radius: 0.0.into() });
    }
    /// Writes one line. `at` is half way up it, and at its start, middle or end as `align` says. Gives how large it is.
    pub fn words(&mut self, at: Point, align: Align, size: f32, color: Color, words: &str) -> Size {
        let look = crate::el::text::<()>("").font_size(size).weight(self.weight).look.clone();
        let ask = Ask { spans: Cow::Owned(vec![Span::new(words)]), look: &look, color, scale: self.text_scale, link: color, right: false };
        let layout = self.text.layout(&ask, None);
        let size = Size::new(f64::from(layout.width()), f64::from(layout.height()));
        let back = match align {
            Align::Start | Align::Stretch => 0.0,
            Align::Center => size.width / 2.0,
            Align::End => size.width,
        };
        self.out.push(Op::Words(Words { layout, light: None, link: None, at: at + self.at - Vec2::new(back, size.height / 2.0) }));
        size
    }
    /// The [`words`](Self::words) that `draw` writes are this heavy: 400 is as usual, 700 is bold.
    pub fn weight(&mut self, weight: f32, draw: impl FnOnce(&mut Self)) {
        let before = std::mem::replace(&mut self.weight, weight);
        draw(self);
        self.weight = before;
    }
    /// What `draw` draws is cut off at the edge of a box.
    pub fn clip(&mut self, rect: Rect, radius: impl Into<RoundedRectRadii>, draw: impl FnOnce(&mut Self)) {
        self.out.push(Op::PushClip { rect: rect + self.at, radius: radius.into() });
        draw(self);
        self.out.push(Op::Pop);
    }
    /// What `draw` draws can be seen through: 1 not at all, 0 altogether.
    pub fn opacity(&mut self, opacity: f32, draw: impl FnOnce(&mut Self)) {
        self.out.push(Op::PushOpacity(opacity.clamp(0.0, 1.0)));
        draw(self);
        self.out.push(Op::Pop);
    }
    /// What `draw` draws is moved, turned or made larger, around the corner of the canvas.
    pub fn moved(&mut self, by: Affine, draw: impl FnOnce(&mut Self)) {
        self.out.push(Op::PushMove(Affine::translate(self.at) * by * Affine::translate(-self.at)));
        draw(self);
        self.out.push(Op::Pop);
    }
}
