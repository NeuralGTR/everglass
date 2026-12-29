use std::rc::Rc;
use std::sync::Arc;

use kurbo::{Affine, BezPath, Point, Rect, RoundedRectRadii, Shape};
use parley::PositionedLayoutItem;
use peniko::{Color, FontData};

use crate::image::Image;
use crate::text::{InkChip, TextLayout};

/// Who a picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    /// The person at the screen.
    Screen,
    /// An agent, a test or a bug report: anything marked [`secret`](crate::El::secret) is covered.
    Shared,
}

/// What an area is painted with.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// One colour.
    Solid(Color),
    /// Colours along a line. The angle is in degrees: 0 runs to the right, 90 down.
    Linear {
        /// Which way it goes, in degrees: 0 is to the right, 90 down.
        angle: f64,
        /// The colours, and where each is, from 0 to 1.
        stops: Vec<(f32, Color)>,
    },
}

/// Letters of one font, ready to draw.
pub struct GlyphRun<'a> {
    /// The font.
    pub font: &'a FontData,
    /// The size of the letters.
    pub size: f32,
    /// Where the font stands on its axes, such as its weight.
    pub coords: &'a [i16],
    /// Slant a font without an italic, in degrees.
    pub skew: Option<f32>,
    /// Thicken a font without a bold.
    pub embolden: bool,
    /// The colour of the letters.
    pub color: Color,
    /// Glyph id, x and y of its origin.
    pub glyphs: &'a [(u32, f32, f32)],
}

/// A light on letters: its colour is strongest at `at`, and gone `reach` to the left and right of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// The colour in its middle.
    pub color: Color,
    /// Where its middle is, from left to right.
    pub at: f64,
    /// How far it goes to each side.
    pub reach: f64,
}

/// Text that was laid out, at a place.
#[derive(Clone)]
pub struct Words {
    pub(crate) layout: Rc<TextLayout>,
    /// What shines on its letters.
    pub light: Option<Light>,
    /// Which of its links the pointer is over.
    pub(crate) link: Option<usize>,
    /// Where the text begins.
    pub at: Point,
}

impl PartialEq for Words {
    fn eq(&self, o: &Self) -> bool {
        // Layouts are kept from frame to frame, so the same text is the same layout.
        Rc::ptr_eq(&self.layout, &o.layout) && self.at == o.at && self.light == o.light && self.link == o.link
    }
}

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Words at {:?}", self.at)
    }
}

/// One thing to draw. Coordinates are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A filled box.
    Fill {
        /// The box.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
        /// What it is filled with.
        paint: Paint,
    },
    /// A line around a box, inside its edge.
    Stroke {
        /// The box.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
        /// How wide the line is.
        width: f64,
        /// The colour of the line.
        color: Color,
        /// How long its pieces are and the gaps between them, when it is dashed.
        dash: Option<(f64, f64)>,
    },
    /// A blurred shape behind a box.
    Shadow {
        /// The box that throws it.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
        /// How far it is blurred.
        blur: f64,
        /// Its colour.
        color: Color,
    },
    /// Text.
    Words(Words),
    /// A picture.
    Image {
        /// The picture.
        image: Image,
        /// Where it goes; it is stretched to fit.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
    },
    /// A shape, filled or as a line.
    Path {
        /// The shape.
        path: Arc<BezPath>,
        /// Moves and scales the shape to where it goes.
        to: Affine,
        /// Drawn as a line this wide, or filled.
        width: Option<f64>,
        /// Its colour.
        color: Color,
    },
    /// Takes away everything drawn so far, inside this box: the desktop behind the window is seen there.
    Desktop {
        /// The box.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
    },
    /// Blurs everything drawn so far, inside this box: glass.
    Glass {
        /// The box.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
        /// How far it is blurred.
        blur: f64,
    },
    /// Until the matching [`Op::Pop`], only what is in this box is drawn.
    PushClip {
        /// The box.
        rect: Rect,
        /// How round its corners are.
        radius: RoundedRectRadii,
    },
    /// Until the matching [`Op::Pop`], everything is this opaque, from 0 to 1.
    PushOpacity(f32),
    /// Until the matching [`Op::Pop`], everything is moved or scaled.
    PushMove(Affine),
    /// Ends the last clip, opacity or move.
    Pop,
}

impl Op {
    /// Whether it lasts until an [`Op::Pop`].
    pub fn is_push(&self) -> bool {
        matches!(self, Op::PushClip { .. } | Op::PushOpacity(_) | Op::PushMove(_))
    }

    /// The box it draws in; none for what changes how others draw.
    pub fn bounds(&self) -> Option<Rect> {
        Some(match self {
            Op::Fill { rect, .. }
            | Op::Stroke { rect, .. }
            | Op::Image { rect, .. }
            | Op::Glass { rect, .. }
            | Op::Desktop { rect, .. } => *rect,
            Op::Shadow { rect, blur, .. } => rect.inflate(*blur * 1.5, *blur * 1.5),
            Op::Words(w) => {
                let (wide, tall) = (f64::from(w.layout.width().max(w.layout.full_width())), f64::from(w.layout.height()));
                // Letters may lean out of their box, and stand out of it where lines are set close.
                let high = w.layout.lines().flat_map(|l| l.runs()).map(|r| f64::from(r.font_size())).fold(0.0, f64::max);
                Rect::from_origin_size(w.at, (wide, tall)).inflate(tall.min(24.0), 4.0 + high / 2.0)
            }
            Op::Path { path, to, width, .. } => {
                let w = width.unwrap_or(0.0);
                to.transform_rect_bbox(path.bounding_box().inflate(w, w))
            }
            _ => return None,
        })
    }
}

/// A frame: what to draw, in order. Two frames that are equal look the same.
pub type Drawing = Vec<Op>;

impl Words {
    /// The light that sweeps over it at `turn`, from 0 to 1. It comes from outside and leaves on the other side, so for a part
    /// of the turn there is none.
    pub(crate) fn lit(mut self, color: Color, turn: f64) -> Self {
        let lines = || self.layout.lines().map(|l| (f64::from(l.metrics().offset), f64::from(l.metrics().advance)));
        let from = lines().map(|(x, _)| x).fold(f64::INFINITY, f64::min);
        let wide = lines().map(|(x, w)| x + w).fold(0.0, f64::max) - from;
        // As a gradient 2.5 times as wide as the text, with the light in its middle third, that moves from 150% to -50%.
        let (at, reach) = (wide * (3.0 * turn - 1.0), wide * 0.375);
        self.light = (wide > 0.0 && at > -reach && at < wide + reach).then_some(Light { color, at: self.at.x + from + at, reach });
        self
    }

    /// The boxes behind its chips.
    pub(crate) fn chips(&self) -> Vec<(Rect, InkChip)> {
        let mut out: Vec<(Rect, InkChip)> = Vec::new();
        for line in self.layout.lines() {
            let first = out.len();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(g) = item else { continue };
                let Some(chip) = g.style().brush.chip else { continue };
                let (wide, high) = (f64::from(chip.pad.0), f64::from(chip.pad.1));
                let m = g.run().font_metrics();
                let (x, base) = (self.at.x + f64::from(g.offset()), self.at.y + f64::from(g.baseline()));
                let end = x + f64::from(g.advance());
                let (top, bottom) = (base - f64::from(m.ascent) - high, base + f64::from(m.descent) + high);
                match out[first..].last_mut() {
                    // The runs of one chip.
                    Some((r, c)) if (r.x1 - x).abs() < 0.5 && *c == chip => {
                        *r = Rect::new(r.x0, r.y0.min(top), end, r.y1.max(bottom));
                    }
                    _ => {
                        // One that goes on from the line before has no room there.
                        let room = if g.offset() < 0.5 { 0.0 } else { wide };
                        out.push((Rect::new(x - room, top, end, bottom), chip));
                    }
                }
            }
        }
        out
    }

    /// The boxes of the drawings in its lines, and which span each of them is.
    pub(crate) fn drawings(&self) -> Vec<(usize, Rect)> {
        let items = self.layout.lines().flat_map(|l| l.items().collect::<Vec<_>>());
        items
            .filter_map(|item| {
                let PositionedLayoutItem::InlineBox(b) = item else { return None };
                let at = self.at + (f64::from(b.x), f64::from(b.y));
                Some((b.id as usize, Rect::from_origin_size(at, (f64::from(b.width), f64::from(b.height)))))
            })
            .collect()
    }

    /// The boxes behind its marked parts, as tall as their lines.
    pub(crate) fn marks(&self) -> Vec<(Rect, Color)> {
        let mut out = Vec::new();
        for line in self.layout.lines() {
            let m = line.metrics();
            let (top, bottom) = (self.at.y + f64::from(m.block_min_coord), self.at.y + f64::from(m.block_max_coord));
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(g) = item else { continue };
                let Some([r, gr, b, a]) = g.style().brush.behind else { continue };
                let x = self.at.x + f64::from(g.offset());
                out.push((Rect::new(x, top, x + f64::from(g.advance()), bottom), Color::from_rgba8(r, gr, b, a)));
            }
        }
        out
    }

    /// Draws it, with what is behind and under its parts.
    pub(crate) fn paint(self, c: &mut Drawing) {
        if !self.layout.marked {
            return c.push(Op::Words(self));
        }
        let fill = |rect, radius, color| Op::Fill { rect, radius: f64::into(radius), paint: Paint::Solid(color) };
        c.extend(self.marks().into_iter().map(|(b, color)| fill(b, 0.0, color)));
        let paint = |[r, g, b, a]: [u8; 4]| Color::from_rgba8(r, g, b, a);
        for (b, chip) in self.chips() {
            c.push(fill(b, f64::from(chip.radius), paint(chip.fill)));
            if let Some(edge) = chip.edge {
                c.push(Op::Stroke { rect: b, radius: f64::from(chip.radius).into(), width: 1.0, color: paint(edge), dash: None });
            }
        }
        let waves = self.waves();
        c.push(Op::Words(self));
        c.extend(waves);
    }

    /// The wavy lines under its parts.
    fn waves(&self) -> Vec<Op> {
        let mut out = Vec::new();
        for item in self.layout.lines().flat_map(|l| l.items().collect::<Vec<_>>()) {
            let PositionedLayoutItem::GlyphRun(g) = item else { continue };
            let Some([r, gr, b, a]) = g.style().brush.wavy else { continue };
            let from = self.at + (f64::from(g.offset()), f64::from(g.baseline()) + 3.0);
            let mut path = BezPath::new();
            path.move_to(from);
            let steps = (f64::from(g.advance()) / 2.0).ceil().max(1.0) as usize;
            for k in 1..=steps {
                path.line_to(from + (k as f64 * 2.0, if k % 2 == 1 { 2.0 } else { 0.0 }));
            }
            let color = Color::from_rgba8(r, gr, b, a);
            out.push(Op::Path { path: Arc::new(path), to: Affine::IDENTITY, width: Some(1.0), color });
        }
        out
    }

    /// Hands over the letters, run by run, and the lines under and through them.
    pub fn each(&self, mut letters: impl FnMut(GlyphRun<'_>), mut line: impl FnMut(Rect, Color)) {
        let o = self.at;
        let mut glyphs = Vec::new();
        for item in self.layout.lines().flat_map(|l| l.items().collect::<Vec<_>>()) {
            let PositionedLayoutItem::GlyphRun(g) = item else { continue };
            let (run, style) = (g.run(), g.style());
            let [r, gr, b, a] = style.brush.color;
            let color = Color::from_rgba8(r, gr, b, a);
            glyphs.clear();
            glyphs.extend(g.positioned_glyphs().map(|p| (p.id, p.x + o.x as f32, p.y + o.y as f32)));
            let how = run.synthesis();
            let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
            letters(GlyphRun {
                font: run.font(),
                size: run.font_size(),
                coords: &coords,
                skew: how.skew(),
                embolden: how.embolden(),
                color,
                glyphs: &glyphs,
            });
            let m = run.font_metrics();
            let mut rule = |offset: f32, size: f32, color: Color| {
                let x = o.x + f64::from(g.offset());
                let y = o.y + f64::from(g.baseline() - offset);
                line(Rect::new(x, y, x + f64::from(g.advance()), y + f64::from(size.max(1.0))), color);
            };
            if style.underline.is_some() {
                let ink = &style.brush;
                let lit = ink.lit.filter(|(_, link)| self.link == Some(*link)).map(|(c, _)| c);
                let own = lit.or(ink.line).map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a));
                rule(m.underline_offset, m.underline_size, own.unwrap_or(color));
            }
            if style.strikethrough.is_some() {
                rule(m.strikethrough_offset, m.strikethrough_size, color);
            }
        }
    }
}
