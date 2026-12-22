//! Paints Everglass apps.
//!
//! The processor and the graphics card are driven by the same drawing code, so a picture made without a screen shows
//! what the window shows.

use everglass_core::{Canvas, Color, GlyphRun, Rect};
use kurbo::{Affine, Diagonal2, RoundedRect, Shape, Stroke};

macro_rules! painter {
    ($(#[$doc:meta])* $name:ident, $scene:ty, $resources:ty) => {
        $(#[$doc])*
        pub struct $name<'a> {
            scene: &'a mut $scene,
            resources: &'a mut $resources,
        }

        impl<'a> $name<'a> {
            /// `scale` is how many physical pixels a logical one is.
            pub fn new(scene: &'a mut $scene, resources: &'a mut $resources, scale: f64) -> Self {
                scene.set_transform(Affine::scale(scale));
                Self { scene, resources }
            }
        }

        impl Canvas for $name<'_> {
            fn fill(&mut self, rect: Rect, radius: f64, color: Color) {
                self.scene.set_paint(color);
                if radius > 0.0 {
                    self.scene.fill_path(&rounded(rect, radius));
                } else {
                    self.scene.fill_rect(&rect);
                }
            }

            fn stroke(&mut self, rect: Rect, radius: f64, width: f64, color: Color) {
                self.scene.set_paint(color);
                self.scene.set_stroke(Stroke::new(width));
                // Inside the box, as its layout counts it.
                let r = rect.inset(-width / 2.0);
                self.scene.stroke_path(&rounded(r, (radius - width / 2.0).max(0.0)));
            }

            fn shadow(&mut self, rect: Rect, radius: f64, blur: f64, color: Color) {
                self.scene.set_paint(color);
                self.scene.fill_blurred_rounded_rect(&rect, radius as f32, (blur / 2.0) as f32);
            }

            fn glyphs(&mut self, run: GlyphRun<'_>) {
                self.scene.set_paint(run.color);
                let mut b = self.scene.glyph_run(self.resources, run.font).font_size(run.size).hint(false).normalized_coords(run.coords);
                if let Some(degrees) = run.skew {
                    b = b.glyph_transform(Affine::skew(f64::from(degrees).to_radians().tan(), 0.0));
                }
                if run.embolden {
                    let by = f64::from(run.size) / 48.0;
                    b = b.font_embolden(glifo::FontEmbolden::new(Diagonal2::new(by, by)));
                }
                // A letter that can't be drawn leaves a gap; the rest of the text still shows.
                let _ = b.fill_glyphs(run.glyphs.iter().map(|(id, x, y)| glifo::Glyph { id: *id, x: *x, y: *y }));
            }

            fn push_clip(&mut self, rect: Rect, radius: f64) {
                if radius > 0.0 {
                    self.scene.push_clip_path(&rounded(rect, radius));
                } else {
                    self.scene.push_clip_rect(&rect);
                }
            }

            fn pop_clip(&mut self) {
                self.scene.pop_clip();
            }

            fn push_opacity(&mut self, opacity: f32) {
                self.scene.push_opacity_layer(opacity);
            }

            fn pop_opacity(&mut self) {
                self.scene.pop_layer();
            }
        }
    };
}

fn rounded(r: Rect, radius: f64) -> kurbo::BezPath {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    RoundedRect::from_rect(r, radius).to_path(0.05)
}

#[cfg(feature = "cpu")]
painter!(
    /// Paints with the processor: no window, screen or graphics card needed.
    CpuCanvas,
    vello_cpu::RenderContext,
    vello_cpu::Resources
);

#[cfg(feature = "gpu")]
painter!(
    /// Paints with the graphics card.
    GpuCanvas,
    vello_gpu::Scene,
    vello_gpu::Resources
);

#[cfg(feature = "cpu")]
pub use vello_cpu;
#[cfg(feature = "gpu")]
pub use vello_gpu;

/// A picture: rows of red, green, blue and alpha bytes.
#[cfg(feature = "cpu")]
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u16,
    pub height: u16,
    pub rgba: Vec<u8>,
}

/// Paints the app as it is now, without a screen.
#[cfg(feature = "cpu")]
pub fn picture(app: &mut dyn everglass_core::Drive, mode: everglass_core::PaintMode) -> Picture {
    let (size, scale) = (app.env().size, app.env().scale);
    let side = |v: f64| (v * scale).round().clamp(1.0, 16384.0) as u16;
    let (width, height) = (side(size.width), side(size.height));
    let mut scene = vello_cpu::RenderContext::new(width, height);
    let mut resources = vello_cpu::Resources::new();
    app.paint(&mut CpuCanvas::new(&mut scene, &mut resources, scale), mode);
    let mut out = vello_cpu::Pixmap::new(width, height);
    scene.flush();
    scene.render(&mut out, &mut resources);
    Picture { width, height, rgba: out.take_rgba8(peniko::ImageAlphaType::Alpha) }
}
