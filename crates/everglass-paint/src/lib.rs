//! Paints Everglass apps.
//!
//! The processor and the graphics card are driven by the same drawing code, so a picture made without a screen shows
//! what the window shows.
#![warn(missing_docs)]

use everglass_core::{Drawing, Image, Light, Op, Paint, Rect};
use kurbo::{Affine, Diagonal2, RoundedRect, RoundedRectRadii, Shape, Stroke};
use peniko::color::DynamicColor;
use peniko::{BlendMode, ColorStop, Compose, Gradient, ImageBrush, ImageQuality, ImageSampler, Mix};

mod change;
pub use change::changed;

fn round(r: &RoundedRectRadii) -> bool {
    [r.top_left, r.top_right, r.bottom_right, r.bottom_left].iter().any(|r| *r > 0.0)
}

fn rounded(r: Rect, radius: RoundedRectRadii) -> kurbo::BezPath {
    let most = (r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let fit = |r: f64| r.clamp(0.0, most);
    let radius = RoundedRectRadii::new(fit(radius.top_left), fit(radius.top_right), fit(radius.bottom_right), fit(radius.bottom_left));
    RoundedRect::from_rect(r, radius).to_path(0.05)
}

/// The colours along a line through the middle of the box, long enough to reach its corners.
fn gradient(rect: Rect, angle: f64, stops: &[(f32, everglass_core::Color)]) -> Gradient {
    let (sin, cos) = angle.to_radians().sin_cos();
    let half = (rect.width() * cos.abs() + rect.height() * sin.abs()) / 2.0;
    let by = kurbo::Vec2::new(cos, sin) * half;
    let mut g = Gradient::new_linear(rect.center() - by, rect.center() + by);
    g.stops.extend(stops.iter().map(|(at, c)| ColorStop { offset: at.clamp(0.0, 1.0), color: DynamicColor::from_alpha_color(*c) }));
    g
}

/// Letters of one colour with a light on them.
fn lit(color: everglass_core::Color, light: Light) -> Gradient {
    let mut g = Gradient::new_linear((light.at - light.reach, 0.0), (light.at + light.reach, 0.0));
    let stop = |(offset, c)| ColorStop { offset, color: DynamicColor::from_alpha_color(c) };
    g.stops.extend([(0.0, color), (0.5, light.color), (1.0, color)].map(stop));
    g
}

/// A line in pieces, as many as go around the shape without a rest.
fn dashes(line: Stroke, dash: Option<(f64, f64)>, around: &kurbo::BezPath) -> Stroke {
    let Some((piece, gap)) = dash.filter(|(p, g)| *p > 0.0 && *g > 0.0) else { return line };
    let long = kurbo::Shape::perimeter(around, 0.1);
    let fit = long / (long / (piece + gap)).round().max(1.0) / (piece + gap);
    // The first begins in the middle of a piece, so that corners look alike.
    line.with_caps(kurbo::Cap::Butt).with_dashes(piece * fit / 2.0, [piece * fit, gap * fit])
}

/// Where a letter goes: on a whole pixel from top to bottom, and on a quarter of one from left to right. A letter that was
/// drawn before can be shown again there, and letters stand on one line however they are drawn.
fn snapped(to: Affine, x: f32, y: f32) -> (f32, f32) {
    let [scale, _, _, _, left, top] = to.as_coeffs();
    // A hair to the right, so that no rounding later on falls below it.
    const HAIR: f64 = 0.01;
    // A half always goes the same way, also left of zero: a part of a window has to look like the whole.
    let near = |v: f64| (v + 0.5).floor();
    let x = near((f64::from(x) * scale + left) * 4.0) / 4.0 + HAIR;
    let y = near(f64::from(y) * scale + top) + HAIR;
    (((x - left) / scale) as f32, ((y - top) / scale) as f32)
}

/// How the pushes that are open at a point have to be undone.
#[derive(Clone, Copy)]
enum Open {
    Clip,
    Opacity,
    Move(Affine),
}

macro_rules! painter {
    ($(#[$doc:meta])* $name:ident, $part:ident, $vello:ident, $source:expr) => {
        $(#[$doc])*
        pub fn $name(scene: &mut $vello::Scene2, resources: &mut $vello::Resources, scale: f64, drawing: &Drawing) {
            $part(scene, resources, scale, drawing, None);
        }

        /// Paints only this part of a drawing, in whole pixels. Its upper left corner is that of the scene.
        pub fn $part(scene: &mut $vello::Scene2, resources: &mut $vello::Resources, scale: f64, drawing: &Drawing, part: Option<Rect>) {
            use $vello::filter_effects::{EdgeMode, Filter, FilterPrimitive};
            type Scene = $vello::Scene2;
            type Resources = $vello::Resources;
            use $vello::KEEPS;

            fn play(scene: &mut Scene, resources: &mut Resources, base: Affine, ops: &[Op], only: Option<Rect>, depth: u8) {
                let scale = base.as_coeffs()[0];
                let mut to = base;
                let mut open: Vec<Open> = Vec::new();
                scene.set_transform(to);
                for (k, op) in ops.iter().enumerate() {
                    if let (Some(only), Some(b)) = (only, op.bounds())
                        && (to.transform_rect_bbox(b)).intersect(only).area() <= 0.0
                    {
                        continue;
                    }
                    match op {
                        Op::Fill { rect, radius, paint } => {
                            match paint {
                                Paint::Solid(c) => scene.set_paint(*c),
                                Paint::Linear { angle, stops } => scene.set_paint(gradient(*rect, *angle, stops)),
                            }
                            if round(radius) { scene.fill_path(&rounded(*rect, *radius)) } else { scene.fill_rect(rect) }
                        }
                        Op::Stroke { rect, radius, width, color, dash } => {
                            scene.set_paint(*color);
                            // Inside the box, as its layout counts it.
                            let line = rounded(rect.inset(-width / 2.0), {
                                let less = |r: f64| (r - width / 2.0).max(0.0);
                                RoundedRectRadii::new(less(radius.top_left), less(radius.top_right), less(radius.bottom_right), less(radius.bottom_left))
                            });
                            scene.set_stroke(dashes(Stroke::new(*width), *dash, &line));
                            scene.stroke_path(&line);
                        }
                        Op::Shadow { rect, radius, blur, color } => {
                            scene.set_paint(*color);
                            scene.fill_blurred_rounded_rect(rect, {
                                // A blurred corner looks the same with the roundest of them.
                                radius.top_left.max(radius.top_right).max(radius.bottom_right).max(radius.bottom_left) as f32
                            }, (blur / 2.0) as f32);
                        }
                        Op::Words(words) => {
                            let mut lines = Vec::new();
                            // Letters are drawn once and kept, but not each size that they pass through while something grows.
                            let kept = to.as_coeffs()[..4] == base.as_coeffs()[..4];
                            words.each(
                                |run| {
                                    match words.light {
                                        Some(l) => scene.set_paint(lit(run.color, l)),
                                        None => scene.set_paint(run.color),
                                    }
                                    let mut b = scene.glyph_run(resources, run.font).atlas_cache(kept && KEEPS);
                                    b = b.font_size(run.size).hint(false).normalized_coords(run.coords);
                                    if let Some(degrees) = run.skew {
                                        // Down is positive here, so leaning right is a negative skew.
                                        b = b.glyph_transform(Affine::skew(-f64::from(degrees).to_radians().tan(), 0.0));
                                    }
                                    if run.embolden {
                                        let by = f64::from(run.size) / 48.0;
                                        b = b.font_embolden(glifo::FontEmbolden::new(Diagonal2::new(by, by)));
                                    }
                                    // A letter that can't be drawn leaves a gap; the rest of the text still shows.
                                    let _ = b.fill_glyphs(run.glyphs.iter().map(|(id, x, y)| {
                                        let (x, y) = if kept { snapped(to, *x, *y) } else { (*x, *y) };
                                        glifo::Glyph { id: *id, x, y }
                                    }));
                                },
                                |rect, color| lines.push((rect, color)),
                            );
                            for (rect, color) in lines {
                                scene.set_paint(color);
                                scene.fill_rect(&rect);
                            }
                        }
                        Op::Image { image, rect, radius } => {
                            let image = image.at_width(rect.width() * scale);
                            let (w, h) = (f64::from(image.width()), f64::from(image.height()));
                            let sampler = ImageSampler { quality: ImageQuality::Medium, ..Default::default() };
                            scene.set_paint(ImageBrush { image: $source(&image), sampler });
                            scene.set_paint_transform(
                                Affine::translate(rect.origin().to_vec2()) * Affine::scale_non_uniform(rect.width() / w, rect.height() / h),
                            );
                            if round(radius) { scene.fill_path(&rounded(*rect, *radius)) } else { scene.fill_rect(rect) }
                            scene.reset_paint_transform();
                        }
                        Op::Path { path, to: place, width, color } => {
                            scene.set_paint(*color);
                            scene.set_transform(to * *place);
                            match width {
                                Some(w) => {
                                    scene.set_stroke(Stroke::new(*w).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round));
                                    scene.stroke_path(path);
                                }
                                None => scene.fill_path(path),
                            }
                            scene.set_transform(to);
                        }
                        Op::Desktop { rect, radius } if depth == 0 => {
                            scene.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestOut));
                            scene.set_paint(everglass_core::Color::BLACK);
                            if round(radius) { scene.fill_path(&rounded(*rect, *radius)) } else { scene.fill_rect(rect) }
                            scene.pop_layer();
                        }
                        // Behind glass the window is solid: the words there would be seen sharp through the blurred ones.
                        Op::Desktop { .. } => {}
                        // What is behind is drawn once more, blurred. Glass behind glass is left out of that.
                        Op::Glass { rect, radius, blur } if depth == 0 => {
                            let deviation = blur / 2.0 * scale;
                            // A plain clip doesn't hold what a filter spreads; a layer does.
                            scene.push_clip_layer(&rounded(*rect, *radius));
                            scene.set_transform(base);
                            scene.push_filter_layer(Filter::from_primitive(FilterPrimitive::gaussian_blur(
                                deviation as f32,
                                EdgeMode::None,
                            )));
                            let far = change::reach(*blur, scale);
                            let near = to.transform_rect_bbox(*rect).inflate(far, far);
                            // It reaches past the window's edge too, or the blur would fade there.
                            if let Some(Op::Fill { paint: Paint::Solid(c), .. }) = ops.first() {
                                scene.set_transform(Affine::IDENTITY);
                                scene.set_paint(*c);
                                scene.fill_rect(&near);
                            }
                            play(scene, resources, base, &ops[..k], Some(near), depth + 1);
                            scene.pop_layer();
                            scene.pop_layer();
                            scene.set_transform(to);
                        }
                        Op::Glass { .. } => {}
                        Op::PushClip { rect, radius } => {
                            if round(radius) { scene.push_clip_path(&rounded(*rect, *radius)) } else { scene.push_clip_rect(rect) }
                            open.push(Open::Clip);
                        }
                        Op::PushOpacity(o) => {
                            scene.push_opacity_layer(*o);
                            open.push(Open::Opacity);
                        }
                        Op::PushMove(by) => {
                            open.push(Open::Move(to));
                            to *= *by;
                            scene.set_transform(to);
                        }
                        Op::Pop => match open.pop() {
                            Some(Open::Clip) => scene.pop_clip(),
                            Some(Open::Opacity) => scene.pop_layer(),
                            Some(Open::Move(was)) => {
                                to = was;
                                scene.set_transform(to);
                            }
                            None => {}
                        },
                    }
                }
                for o in open.into_iter().rev() {
                    match o {
                        Open::Clip => scene.pop_clip(),
                        Open::Opacity => scene.pop_layer(),
                        Open::Move(_) => {}
                    }
                }
            }
            let base = part.map_or(Affine::IDENTITY, |p| Affine::translate(-p.origin().to_vec2())) * Affine::scale(scale);
            play(scene, resources, base, drawing, part.map(|p| p.with_origin((0.0, 0.0))), 0);
        }
    };
}

#[cfg(feature = "cpu")]
mod cpu {
    /// One picture is all that is made with it, so there is nothing to keep letters for.
    pub const KEEPS: bool = false;
    pub use vello_cpu::*;
    pub type Scene2 = vello_cpu::RenderContext;

    pub fn source(i: &super::Image) -> ImageSource {
        let about = PixelMetadata { may_have_transparency: i.has_clear_parts(), alpha_type: peniko::ImageAlphaType::AlphaPremultiplied };
        let pixels = Pixmap::from_parts(i.pixels().as_ref().clone(), i.width() as u16, i.height() as u16, about);
        ImageSource::Pixmap(std::sync::Arc::new(pixels))
    }
}

#[cfg(feature = "gpu")]
mod gpu {
    pub const KEEPS: bool = true;
    pub use vello_gpu::*;
    pub type Scene2 = vello_gpu::Scene;

    pub fn source(i: &super::Image) -> ImageSource {
        ImageSource::ExternalTexture {
            id: TextureId(i.id()),
            source_region: TextureRegion::Full,
            may_have_transparency: i.has_clear_parts(),
        }
    }
}

#[cfg(feature = "cpu")]
painter!(
    /// Paints with the processor: no window, screen or graphics card needed.
    paint_cpu,
    paint_cpu_part,
    cpu,
    cpu::source
);

#[cfg(feature = "gpu")]
painter!(
    /// Paints with the graphics card. Pictures have to be bound as textures under their [`id`](Image::id).
    paint_gpu,
    paint_gpu_part,
    gpu,
    gpu::source
);

/// The pictures a drawing shows, at the size it shows them.
pub fn images(drawing: &Drawing, scale: f64) -> Vec<Image> {
    let mut out: Vec<Image> = Vec::new();
    for op in drawing {
        if let Op::Image { image, rect, .. } = op {
            let image = image.at_width(rect.width() * scale);
            if !out.contains(&image) {
                out.push(image);
            }
        }
    }
    out
}

#[cfg(feature = "cpu")]
pub use vello_cpu;
#[cfg(feature = "gpu")]
pub use vello_gpu;

/// A picture: rows of red, green, blue and alpha bytes.
#[cfg(feature = "cpu")]
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// How many pixels wide.
    pub width: u16,
    /// How many pixels tall.
    pub height: u16,
    /// Red, green, blue and alpha for each pixel, row after row.
    pub rgba: Vec<u8>,
}

/// Paints the app as it is now, without a screen.
#[cfg(feature = "cpu")]
pub fn picture(app: &mut dyn everglass_core::Drive, mode: everglass_core::PaintMode) -> Picture {
    let drawing = app.paint(mode);
    let (size, scale) = (app.env().size, app.env().scale);
    let side = |v: f64| (v * scale).round().clamp(1.0, 16384.0) as u16;
    let (width, height) = (side(size.width), side(size.height));
    let mut scene = vello_cpu::RenderContext::new(width, height);
    let mut resources = vello_cpu::Resources::new();
    paint_cpu(&mut scene, &mut resources, scale, &drawing);
    let mut out = vello_cpu::Pixmap::new(width, height);
    scene.flush();
    scene.render(&mut out, &mut resources);
    Picture { width, height, rgba: out.take_rgba8(peniko::ImageAlphaType::Alpha) }
}

#[cfg(all(test, feature = "cpu"))]
mod tests {
    use super::*;
    use everglass_core::{Color, Size};

    fn draw(drawing: &Drawing) -> Vec<[u8; 4]> {
        let size = Size::new(80.0, 40.0);
        let mut scene = vello_cpu::RenderContext::new(size.width as u16, size.height as u16);
        let mut resources = vello_cpu::Resources::new();
        paint_cpu(&mut scene, &mut resources, 1.0, drawing);
        let mut out = vello_cpu::Pixmap::new(size.width as u16, size.height as u16);
        scene.flush();
        scene.render(&mut out, &mut resources);
        out.take_rgba8(peniko::ImageAlphaType::Alpha).as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn glass_blurs_what_is_behind_it_and_nothing_else() {
        let fill = |rect, c| Op::Fill { rect, radius: 0.0.into(), paint: Paint::Solid(c) };
        // Black on the left, white on the right.
        let mut drawing = vec![fill(Rect::new(0.0, 0.0, 80.0, 40.0), Color::BLACK), fill(Rect::new(40.0, 0.0, 80.0, 40.0), Color::WHITE)];
        let plain = draw(&drawing);
        drawing.push(Op::Glass { rect: Rect::new(20.0, 10.0, 60.0, 30.0), radius: 0.0.into(), blur: 12.0 });
        let glass = draw(&drawing);
        let at = |x: usize, y: usize| glass[y * 80 + x][0];
        assert!((40..120).contains(&at(38, 20)) && (135..215).contains(&at(42, 20)), "{} {}", at(38, 20), at(42, 20));
        for (i, (a, b)) in plain.iter().zip(&glass).enumerate() {
            let (x, y) = (i % 80, i / 80);
            if !(20..60).contains(&x) || !(10..30).contains(&y) {
                assert_eq!(a, b, "at {x},{y}");
            }
        }
    }

    /// Words, glass, clips and see-through parts, of which something else moves each time.
    struct Busy(u32);
    impl everglass_core::App for Busy {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut everglass_core::Cx<()>) {
            self.0 += 1;
        }
        fn view(&self, _: &everglass_core::Env) -> everglass_core::El<()> {
            use everglass_core::{col, row, stack, text};
            let k = self.0;
            let at = |step: u32| (k / step % 5) as f32 * 13.3;
            let lines = (0..9).map(|i| {
                text(format!("Line {} gjÅ", if k.is_multiple_of(2) && i == k % 9 { k } else { i })).font_size(13.0).line_height(0.8)
            });
            let boxed =
                row().absolute(Some(20.0), None, None, Some(10.0 + at(3))).size(40.0, 26.0).radius(7.0).fill(Color::from_rgb8(200, 40, 40));
            let boxed = boxed.shadow(3.0, 9.0, Color::BLACK).child(everglass_core::rich(vec![everglass_core::Span::new("ab").italic()]));
            let faint = row()
                .absolute(Some(70.0), None, None, Some(120.0))
                .opacity(0.4 + 0.1 * (k / 7 % 3) as f32)
                .child(text("Faint").font_size(22.0));
            let glass = row()
                .absolute(Some(35.0), None, None, Some(60.0))
                .size(70.0, 40.0)
                .radius(9.0)
                .glass(8.0)
                .fill(Color::WHITE.with_alpha(0.2));
            let clipped = col()
                .absolute(Some(90.0), None, None, Some(90.0))
                .size(60.0, 24.0)
                .radius(6.0)
                .clip()
                .fill(Color::from_rgb8(220, 230, 255));
            let clipped = clipped.child(text("Cut off here").pt(at(5)));
            let all = stack().w_full().h_full().fill(Color::WHITE).color(Color::BLACK).child(col().children(lines));
            all.child(boxed).child(faint).child(clipped).maybe((k % 20 < 9).then_some(glass))
        }
    }

    /// Drawing only what changed over the frame before gives the same picture as drawing all of it.
    #[test]
    fn a_part_drawn_anew_looks_like_the_whole() {
        use everglass_core::Drive;
        let (wide, high, scale) = (400_u16, 260_u16, 2.0);
        let env = everglass_core::Env { size: Size::new(200.0, 130.0), scale, ..Default::default() };
        let mut app = everglass_core::Runtime::new(Busy(0), env, everglass_core::Fonts::Bundled);
        let paint = |drawing: &Drawing, part: Option<Rect>| {
            let (w, h) = part.map_or((wide, high), |p| (p.width() as u16, p.height() as u16));
            let mut scene = vello_cpu::RenderContext::new(w, h);
            let mut resources = vello_cpu::Resources::new();
            paint_cpu_part(&mut scene, &mut resources, scale, drawing, part);
            let mut out = vello_cpu::Pixmap::new(w, h);
            scene.flush();
            scene.render(&mut out, &mut resources);
            out.take_rgba8(peniko::ImageAlphaType::Alpha).as_chunks::<4>().0.to_vec()
        };
        let mut old = app.paint(everglass_core::PaintMode::Screen);
        let mut shown = paint(&old, None);
        let mut parts = 0;
        for k in 0..60 {
            app.send(());
            app.tick(f64::from(k) / 60.0);
            let new = app.paint(everglass_core::PaintMode::Screen);
            let around = changed(&old, &new, scale);
            if around.is_empty() {
                assert_eq!(old, new);
                continue;
            }
            for part in &around {
                let part = part.intersect(Rect::new(0.0, 0.0, f64::from(wide), f64::from(high))).expand();
                parts += usize::from(part.area() < f64::from(wide) * f64::from(high) / 2.0);
                let (x, y, w) = (part.x0 as usize, part.y0 as usize, part.width() as usize);
                if part.area() > 0.0 {
                    for (i, row) in paint(&new, Some(part)).chunks(w).enumerate() {
                        let from = (y + i) * usize::from(wide) + x;
                        shown[from..from + w].copy_from_slice(row);
                    }
                }
            }
            let whole = paint(&new, None);
            for (i, (a, b)) in shown.iter().zip(&whole).enumerate() {
                let most = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most <= Some(2), "frame {k}: {a:?} and {b:?} at {},{} with {around:?}", i % 400, i / 400);
            }
            (old, shown) = (new, whole);
        }
        assert!(parts > 5, "{parts}");
    }

    /// Numbers that look like chance, the same ones each time.
    struct Chance(u64);
    impl Chance {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % n
        }

        fn thing(&mut self) -> Op {
            let (x, y) = (self.below(90) as f64, self.below(60) as f64);
            let rect = Rect::new(x, y, x + 4.0 + self.below(16) as f64, y + 4.0 + self.below(12) as f64);
            let color = Color::from_rgba8(self.below(256) as u8, self.below(256) as u8, self.below(256) as u8, 255 - self.below(120) as u8);
            match self.below(9) {
                0 => Op::Shadow { rect, radius: 3.0.into(), blur: 4.0, color },
                1 => Op::Stroke { rect, radius: 2.0.into(), width: 1.0, color, dash: None },
                2 => Op::Glass { rect, radius: 3.0.into(), blur: 4.0 },
                3 => Op::Desktop { rect, radius: 3.0.into() },
                _ => Op::Fill { rect, radius: 0.0.into(), paint: Paint::Solid(color) },
            }
        }

        /// Puts a thing somewhere, sometimes within something of its own.
        fn add(&mut self, ops: &mut Drawing) {
            let at = 1 + self.below(ops.len());
            let begin = match self.below(6) {
                0 => Op::PushClip { rect: Rect::new(10.0, 10.0, 60.0 + self.below(30) as f64, 50.0), radius: 0.0.into() },
                1 => Op::PushOpacity(0.5),
                2 => Op::PushMove(Affine::translate((self.below(20) as f64, 5.0))),
                _ => return ops.insert(at, self.thing()),
            };
            let new = [begin, self.thing(), self.thing(), Op::Pop];
            ops.splice(at..at, new);
        }

        /// Takes a thing away. What begins goes with its end, so that what was inside is outside then.
        fn take(&mut self, ops: &mut Drawing) {
            let at = self.below(ops.len());
            if at == 0 || ops[at] == Op::Pop {
                return;
            }
            if ops[at].bounds().is_none() {
                let mut depth = 0;
                let end = ops[at..].iter().position(|op| {
                    depth += if *op == Op::Pop { -1 } else { i32::from(op.bounds().is_none()) };
                    depth == 0
                });
                ops.remove(at + end.unwrap());
            }
            ops.remove(at);
        }
    }

    /// Whatever comes, goes, or is put into something else: outside of the boxes that are given, nothing looks different.
    #[test]
    fn nothing_changes_outside_of_what_changed() {
        let (wide, high) = (112_u16, 80_u16);
        let paint = |drawing: &Drawing| {
            let (mut scene, mut resources) = (vello_cpu::RenderContext::new(wide, high), vello_cpu::Resources::new());
            paint_cpu(&mut scene, &mut resources, 1.0, drawing);
            let mut out = vello_cpu::Pixmap::new(wide, high);
            scene.flush();
            scene.render(&mut out, &mut resources);
            out.data_as_u8_slice().as_chunks::<4>().0.to_vec()
        };
        let mut chance = Chance(7);
        let rect = Rect::new(0.0, 0.0, f64::from(wide), f64::from(high));
        let mut old = vec![Op::Fill { rect, radius: 0.0.into(), paint: Paint::Solid(Color::WHITE) }];
        (0..14).for_each(|_| chance.add(&mut old));
        let (mut shown, mut outside) = (paint(&old), 0);
        for k in 0..600 {
            let mut new = old.clone();
            for _ in 0..=chance.below(3) {
                if new.len() > 40 || chance.below(2) == 0 { chance.take(&mut new) } else { chance.add(&mut new) }
            }
            let boxes = changed(&old, &new, 1.0);
            let now = paint(&new);
            for (i, (a, b)) in shown.iter().zip(&now).enumerate() {
                let at = kurbo::Point::new((i % usize::from(wide)) as f64 + 0.5, (i / usize::from(wide)) as f64 + 0.5);
                if !boxes.iter().any(|r| r.contains(at)) {
                    outside += 1;
                    let most = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(most <= Some(1), "change {k}: {a:?} became {b:?} at {at:?}, outside of {boxes:?}\n{old:?}\n{new:?}");
                }
            }
            (old, shown) = (new, now);
        }
        assert!(outside > 600 * 1000, "{outside}");
    }

    /// Two small things far apart are two boxes, also when one of them came or went, and not all that is between them.
    #[test]
    fn what_changed_far_apart_stays_apart() {
        let fill = |x: f64, y: f64, c| Op::Fill { rect: Rect::new(x, y, x + 10.0, y + 10.0), radius: 0.0.into(), paint: Paint::Solid(c) };
        let old: Drawing = (0..40).map(|i| fill(f64::from(i) * 20.0, f64::from(i) * 20.0, Color::BLACK)).collect();
        let mut new = old.clone();
        new[1] = fill(20.0, 20.0, Color::WHITE);
        new[38] = fill(760.0, 760.0, Color::WHITE);
        let two = changed(&old, &new, 1.0);
        assert!(two.len() == 2 && two.iter().all(|r| r.area() < 2000.0), "{two:?}");
        new.insert(2, fill(40.0, 0.0, Color::WHITE));
        assert_eq!(changed(&old, &new, 1.0).len(), 2);
        assert!(changed(&old, &old, 1.0).is_empty());
    }

    #[test]
    fn a_dashed_border_closes_evenly() {
        let edge = |dash| {
            let rect = Rect::new(5.0, 5.0, 75.0, 35.0);
            let p = draw(&vec![
                Op::Fill { rect: Rect::new(0.0, 0.0, 80.0, 40.0), radius: 0.0.into(), paint: Paint::Solid(Color::WHITE) },
                Op::Stroke { rect, radius: 0.0.into(), width: 2.0, color: Color::BLACK, dash },
            ]);
            // Once around, in the middle of the line, clockwise from the upper left corner.
            let top = (6..74).map(|x| (x, 5)).chain((6..34).map(|y| (74, y)));
            let all = top.chain((6..74).rev().map(|x| (x, 34))).chain((6..34).rev().map(|y| (5, y)));
            all.map(|(x, y): (usize, usize)| p[y * 80 + x][0] < 128).collect::<Vec<_>>()
        };
        assert!(edge(None).iter().all(|on| *on));
        let dashed = edge(Some((7.0, 4.0)));
        // The middle of the line is 192 long: 17 pieces with their gaps.
        let begins = (0..dashed.len()).filter(|i| dashed[*i] && !dashed[(*i + dashed.len() - 1) % dashed.len()]).count();
        assert_eq!(begins, 17);
        let share = dashed.iter().filter(|on| **on).count() as f64 / dashed.len() as f64;
        assert!((0.55..0.72).contains(&share), "{share}");
        // Nothing to divide by.
        assert!(edge(Some((0.0, 0.0))).iter().all(|on| *on));
    }

    /// Nothing but `0` drawn in black on white, in a window of 200 by 60.
    struct Only(fn() -> everglass_core::El<()>);
    impl everglass_core::App for Only {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut everglass_core::Cx<()>) {}
        fn view(&self, _: &everglass_core::Env) -> everglass_core::El<()> {
            everglass_core::row().w_full().h_full().fill(Color::WHITE).color(Color::BLACK).child((self.0)())
        }
    }

    /// Where the ink is: how dark each pixel is, by its place.
    fn ink(el: fn() -> everglass_core::El<()>) -> Vec<(f64, f64, f64)> {
        let env = everglass_core::Env { size: Size::new(200.0, 60.0), ..Default::default() };
        let mut app = everglass_core::Runtime::new(Only(el), env, everglass_core::Fonts::Bundled);
        let p = picture(&mut app, everglass_core::PaintMode::Screen);
        let dark = |(i, px): (usize, &[u8; 4])| ((i % 200) as f64, (i / 200) as f64, f64::from(255 - px[0]));
        p.rgba.as_chunks::<4>().0.iter().enumerate().map(dark).filter(|d| d.2 > 40.0).collect()
    }

    fn middle(ink: &[(f64, f64, f64)], of: fn(&(f64, f64, f64)) -> f64) -> f64 {
        ink.iter().map(|d| of(d) * d.2).sum::<f64>() / ink.iter().map(|d| d.2).sum::<f64>()
    }

    /// Where a red light is on black letters, from left to right, `now` seconds after the start.
    fn light(now: f64, reduced_motion: bool) -> Option<f64> {
        let env = everglass_core::Env { size: Size::new(200.0, 60.0), reduced_motion, ..Default::default() };
        let words = || everglass_core::text("xxxxxxxxxxxxxxxx xxxxxxxx").w(160.0).shimmer(Color::from_rgb8(255, 0, 0), 2.0);
        let mut app = everglass_core::Runtime::new(Only(words), env, everglass_core::Fonts::Bundled);
        use everglass_core::Drive;
        app.tick(now);
        assert_eq!(app.pulsing().is_some(), !reduced_motion);
        let p = picture(&mut app, everglass_core::PaintMode::Screen);
        let red = |(i, px): (usize, &[u8; 4])| ((i % 200) as f64, 0.0, f64::from(px[0].saturating_sub(px[1])));
        let red: Vec<_> = p.rgba.as_chunks::<4>().0.iter().enumerate().map(red).filter(|d| d.2 > 8.0).collect();
        (!red.is_empty()).then(|| middle(&red, |d| d.0))
    }

    #[test]
    fn a_light_sweeps_over_letters_and_leaves_them_as_they_were() {
        // Before it comes, after it went, and one turn later.
        assert_eq!([0.0, 0.2, 1.8, 2.0].map(|now| light(now, false)), [None; 4]);
        let [left, middle, right] = [0.75, 1.0, 1.25].map(|now| light(now, false).unwrap());
        assert!(left + 20.0 < middle && middle + 20.0 < right, "{left} {middle} {right}");
        assert!((light(3.0, false).unwrap() - middle).abs() < 0.5);
        assert_eq!(light(1.0, true), None);
    }

    #[test]
    fn italics_lean_right() {
        let all = ink(|| everglass_core::rich(vec![everglass_core::Span::new("l").italic()]).font_size(40.0));
        let y = middle(&all, |d| d.1);
        let (top, bottom): (Vec<_>, Vec<_>) = all.iter().partition(|d| d.1 < y);
        let (top, bottom) = (middle(&top, |d| d.0), middle(&bottom, |d| d.0));
        assert!(top > bottom + 1.0, "{top} {bottom}");
    }

    #[test]
    fn the_words_of_a_field_are_in_its_middle() {
        let y = middle(&ink(|| everglass_core::input("xxxx").w(200.0).h(60.0)), |d| d.1);
        assert!((27.0..36.0).contains(&y), "{y}");
    }

    #[test]
    fn every_line_of_centred_text_is_in_the_middle() {
        let all = ink(|| everglass_core::text("xxxxxxxxxx xxx").text_center().font_size(16.0).w(100.0));
        let last = all.iter().map(|d| d.1).fold(0.0, f64::max);
        let line: Vec<_> = all.into_iter().filter(|d| d.1 > last - 6.0).collect();
        let x = middle(&line, |d| d.0);
        assert!((45.0..55.0).contains(&x), "{x}");
    }
}
