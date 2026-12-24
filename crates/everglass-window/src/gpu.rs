use std::collections::HashMap;
use std::sync::Arc;

use everglass_core::{Drawing, Image};
use everglass_paint::vello_gpu::{
    MemorySettings, RenderOptions, RenderSettings, RenderTarget, RenderTargetConfig, Renderer, Resources, Scene, TextureBindings, TextureId,
};

use winit::window::Window;

use crate::Error;

/// Draws an app onto a texture.
struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    resources: Resources,
    scene: Scene,
    /// Pictures on the graphics card, and how many frames ago each was last shown.
    pictures: HashMap<u64, OnCard>,
}

/// A picture on the graphics card.
struct OnCard {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// How many frames ago it was last shown.
    age: u32,
    /// Its place can be taken by the next one of its size.
    brief: bool,
}

/// A picture leaves the graphics card after this many frames without it.
const KEEP: u32 = 120;

fn side(v: u32) -> u16 {
    v.clamp(1, 16384) as u16
}

impl Painter {
    fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat, width: u32, height: u32) -> Result<Self, Error> {
        let (device, queue) = Self::device(adapter)?;
        Ok(Self::with(device, queue, format, width, height))
    }

    fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), Error> {
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| Error::new("The graphics card could not be opened", e))
    }

    fn with(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32) -> Self {
        let (width, height) = (side(width), side(height));
        // Letters are drawn once and kept on one page of 8 MB. What finds no room there is drawn each time.
        let mut memory = MemorySettings::default();
        (memory.glyph_atlas_config.max_atlases, memory.glyph_atlas_config.atlas_size) = (1, (1024, 2048));
        let settings = RenderSettings::default().with_memory_settings(memory);
        let target = RenderTargetConfig { format, width, height };
        let (renderer, resources) = Renderer::new_with(&device, &queue, &target, settings);
        Self { device, queue, renderer, resources, scene: Scene::new(width, height), pictures: HashMap::new() }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (side(width), side(height));
        self.scene = Scene::new(width, height);
    }

    fn upload(&mut self, image: &Image) -> OnCard {
        let size = wgpu::Extent3d { width: image.width(), height: image.height(), depth_or_array_layers: 1 };
        // One of a video goes where one before it was.
        let free = |p: &OnCard| p.brief && p.age > 0 && p.texture.size() == size;
        let place = image.is_brief().then(|| self.pictures.iter().find(|(_, p)| free(p)).map(|(id, _)| *id)).flatten();
        let old = place.and_then(|id| self.pictures.remove(&id)).map(|p| p.texture);
        let new = || {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let texture = old.unwrap_or_else(new);
        let rows = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width() * 4), rows_per_image: None };
        self.queue.write_texture(texture.as_image_copy(), image.pixels(), rows, size);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        OnCard { texture, view, age: 0, brief: image.is_brief() }
    }

    fn draw(&mut self, drawing: &Drawing, scale: f64, onto: &wgpu::Texture) -> Result<(), Error> {
        self.pictures.retain(|_, p| {
            p.age += 1;
            p.age < if p.brief { 3 } else { KEEP }
        });
        let mut bound = TextureBindings::new();
        for image in everglass_paint::images(drawing, scale) {
            let view = match self.pictures.get_mut(&image.id()) {
                Some(p) => {
                    p.age = 0;
                    p.view.clone()
                }
                None => {
                    let p = self.upload(&image);
                    let view = p.view.clone();
                    self.pictures.insert(image.id(), p);
                    view
                }
            };
            bound.insert(TextureId(image.id()), view);
        }
        self.scene.reset();
        everglass_paint::paint_gpu(&mut self.scene, &mut self.resources, scale, drawing);
        let view = onto.create_view(&wgpu::TextureViewDescriptor::default());
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // Without a depth buffer: it takes as much memory as the window itself, and little of a screen is painted over.
        let target = RenderTarget { view: &view, depth_view: None };
        self.renderer
            .render(&self.scene, &mut self.resources, &mut commands, target, &bound, RenderOptions::default())
            .map_err(|e| Error::new("The window could not be drawn", e))?;
        self.queue.submit([commands.finish()]);
        Ok(())
    }
}

/// What came of a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    Shown,
    /// It could not be shown now, and has to be drawn again.
    Missed,
}

/// A graphics card that was opened before there was a window.
struct Warm {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    painter: Painter,
}

static WARM: std::sync::Mutex<Option<std::thread::JoinHandle<Option<Warm>>>> = std::sync::Mutex::new(None);

/// Opens the graphics card on another thread, for the first window. On Linux it has to know the screen first.
pub(crate) fn warm_up() {
    if cfg!(not(any(target_os = "macos", target_os = "windows"))) {
        return;
    }
    let work = std::thread::spawn(|| {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, queue) = Painter::device(&adapter).ok()?;
        let painter = Painter::with(device, queue, wgpu::TextureFormat::Bgra8Unorm, 1, 1);
        Some(Warm { instance, adapter, painter })
    });
    if let Ok(mut warm) = WARM.lock() {
        *warm = Some(work);
    }
}

/// The graphics card's side of a window.
pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Painter,
}

impl Gpu {
    pub fn new(window: Arc<Window>) -> Result<Self, Error> {
        let size = window.inner_size();
        let warm = WARM.lock().ok().and_then(|mut w| w.take()).and_then(|w| w.join().ok().flatten());
        let instance = warm.as_ref().map_or_else(wgpu::Instance::default, |w| w.instance.clone());
        let surface = instance.create_surface(window).map_err(|e| Error::new("The window has no surface to draw on", e))?;
        let options = wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() };
        // The one that was opened early may be another than the one the window's screen is on.
        let warm = warm.filter(|w| w.adapter.is_surface_supported(&surface));
        let adapter = match &warm {
            Some(w) => w.adapter.clone(),
            None => pollster::block_on(instance.request_adapter(&options))
                .map_err(|e| Error::new("No graphics card or driver that can draw this window was found", e))?,
        };
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| Error::new("This graphics card can't draw on this window", "no format fits both"))?;
        // Colours are blended as they are written, like everywhere else on the screen.
        let formats = surface.get_capabilities(&adapter).formats;
        let plain = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm];
        if let Some(f) = plain.into_iter().find(|f| formats.contains(f)) {
            config.format = f;
        }
        // Each frame waits for the screen. The first way that a card offers may be another, and draws far more than is seen.
        config.present_mode = wgpu::PresentMode::Fifo;
        let painter = match warm.filter(|_| config.format == wgpu::TextureFormat::Bgra8Unorm) {
            Some(mut w) => {
                w.painter.resize(config.width, config.height);
                w.painter
            }
            None => Painter::new(&adapter, config.format, config.width, config.height)?,
        };
        surface.configure(&painter.device, &config);
        Ok(Self { surface, config, painter })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let most = self.painter.device.limits().max_texture_dimension_2d;
        (self.config.width, self.config.height) = (width.clamp(1, most), height.clamp(1, most));
        self.surface.configure(&self.painter.device, &self.config);
        self.painter.resize(self.config.width, self.config.height);
    }

    pub fn draw(&mut self, drawing: &Drawing, scale: f64) -> Result<Frame, Error> {
        use wgpu::CurrentSurfaceTexture as Current;
        let frame = match self.surface.get_current_texture() {
            Current::Success(f) | Current::Suboptimal(f) => f,
            // The window changed under us: fit it and draw at the next chance.
            Current::Outdated | Current::Lost => {
                self.surface.configure(&self.painter.device, &self.config);
                return Ok(Frame::Missed);
            }
            // Hidden or busy: there is nothing to draw on now.
            Current::Timeout | Current::Occluded => return Ok(Frame::Missed),
            Current::Validation => return Err(Error::new("The window could not be drawn", "the graphics card refused the frame")),
        };
        self.painter.draw(drawing, scale, &frame.texture)?;
        self.painter.queue.present(frame);
        Ok(Frame::Shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use everglass_core::{App, Color, Cx, Drive, El, Env, Fonts, Icon, PaintMode, Runtime, col, icon, image, input, row, stack, text};

    struct Sample(Image);
    impl App for Sample {
        type Msg = String;
        fn update(&mut self, _: String, _: &mut Cx<String>) {}
        fn view(&self, env: &Env) -> El<String> {
            let t = &env.theme;
            col()
                .w_full()
                .h_full()
                .p(24.0)
                .gap(16.0)
                .child(text("Drawn twice").font_size(28.0).bold())
                .child(input("A field").on_input(|s| s).p(12.0).radius(10.0).border(1.0, t.border).fill(t.raised))
                .child(row().size(200.0, 40.0).radius(16.0).fill(t.accent).shadow(4.0, 24.0, Color::from_rgba8(0, 0, 0, 90)).opacity(0.7))
                .child(
                    row()
                        .gap(12.0)
                        .child(row().size(90.0, 44.0).radius(10.0).gradient(35.0, [(0.0, t.accent), (1.0, t.danger)]))
                        .child(image(&self.0).size(60.0, 44.0).radius(8.0))
                        .child(icon(&Icon::lines("M5 12 L10 17 L19 7", 24.0, 3.0).unwrap(), 40.0))
                        .child(
                            stack()
                                .size(120.0, 44.0)
                                .child(text("Behind glass").bold())
                                .child(row().size(80.0, 44.0).radius(12.0).glass(8.0).fill(t.raised.with_alpha(0.3)).border(1.0, t.border)),
                        ),
                )
        }
    }

    /// The pixels of a drawing. The width has to be a multiple of 64.
    fn drawn(painter: &mut Painter, drawing: &Drawing, width: u32, height: u32) -> Vec<u8> {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = painter.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        painter.draw(drawing, 2.0, &texture).unwrap();
        let buffer = painter.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(width * height * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut commands = painter.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
        commands.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, size);
        painter.queue.submit([commands.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        painter.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    }

    /// Every message shows the same words a little larger.
    struct Sizes(f32);
    impl App for Sizes {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {
            self.0 += 0.37;
        }
        fn view(&self, env: &Env) -> El<()> {
            let t = &env.theme;
            let words = "The quick brown fox jumps over the lazy dog, 0123456789 times & more. ÄÖÜ äöü ß éèê ñ ç Жизнь прекрасна Ελλάδα";
            let lines = (0..12).map(|k| {
                let line = text(words).font_size(self.0 + k as f32 * 4.1).color(if k % 2 == 0 { t.text } else { t.accent });
                if k % 3 == 0 { line.bold() } else { line }
            });
            col().w_full().h_full().fill(t.background).children(lines)
        }
    }

    /// Letters are kept on the graphics card. However many there have been, those that are shown are the right ones.
    #[test]
    fn letters_that_are_kept_are_the_right_ones() {
        let Ok(adapter) = pollster::block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let env = Env { size: everglass_core::Size::new(640.0, 480.0), scale: 2.0, ..Env::default() };
        let mut app = Runtime::new(Sizes(8.0), env, Fonts::Bundled);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut painter = Painter::new(&adapter, format, 1280, 960).unwrap();
        for k in 0..150 {
            app.send(());
            app.tick(f64::from(k) / 60.0);
            let drawing = app.paint(PaintMode::Screen);
            let kept = drawn(&mut painter, &drawing, 1280, 960);
            // One that has kept nothing.
            if k % 30 == 29 {
                let new = drawn(&mut Painter::new(&adapter, format, 1280, 960).unwrap(), &drawing, 1280, 960);
                let most = kept.iter().zip(&new).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most < Some(16), "frame {k}: {most:?}");
            }
        }
    }

    /// What a person sees in the window is what an agent sees without one.
    #[test]
    fn the_graphics_card_draws_what_the_processor_draws() {
        let Ok(adapter) = pollster::block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            // Machines in CI may have none; the ones that do check it.
            eprintln!("skipped: no graphics card");
            return;
        };
        let env = Env { size: everglass_core::Size::new(384.0, 256.0), scale: 2.0, ..Env::default() };
        let pixels =
            (0..64 * 48_u32).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 128, if i % 64 < 32 { 255 } else { 120 }]).collect();
        let mut app = Runtime::new(Sample(Image::from_rgba(64, 48, pixels).unwrap()), env, Fonts::Bundled);
        let cpu = everglass_paint::picture(&mut app, PaintMode::Screen);
        let (width, height) = (u32::from(cpu.width), u32::from(cpu.height));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut painter = Painter::new(&adapter, format, width, height).unwrap();
        let gpu = drawn(&mut painter, &app.paint(PaintMode::Screen), width, height);
        let apart = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24);
        let off = cpu.rgba.chunks(4).zip(gpu.chunks(4)).filter(|p| apart(*p)).count();
        let share = off as f64 / f64::from(width * height);
        assert!(share < 0.002, "{:.2}% of the pixels differ", share * 100.0);
        // And it is a picture, not two blanks.
        assert!(gpu.chunks(4).any(|p| p != &gpu[..4]));
    }
}
