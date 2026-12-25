use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use everglass_core::{Drawing, Image, Rect};
use everglass_paint::vello_gpu::{
    MemorySettings, RenderOptions, RenderSettings, RenderTarget, RenderTargetConfig, Renderer, Resources, Scene, TextureBindings, TextureId,
};

use winit::window::Window;

use crate::Error;

/// A part of a window, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    at: (u32, u32),
    size: (u32, u32),
}

impl Part {
    /// The part around this box. Nothing when that is so much of the window that all of it may be drawn as well.
    fn of(around: Rect, width: u32, height: u32) -> Option<Self> {
        // In steps, so that something that moves isn't of another size each time. It may reach past the window's end.
        let along = |from: f64, to: f64, long: u32| {
            let (from, to) = (from.clamp(0.0, f64::from(long)) as u32, to.clamp(0.0, f64::from(long)) as u32);
            (from, to.saturating_sub(from).max(1).next_multiple_of(64))
        };
        let ((x, wide), (y, high)) = (along(around.x0, around.x1, width), along(around.y0, around.y1, height));
        let little = f64::from(wide) * f64::from(high) < 0.6 * f64::from(width) * f64::from(height);
        (little && x < width && y < height).then_some(Self { at: (x, y), size: (wide, high) })
    }

    fn rect(&self) -> Rect {
        Rect::from_origin_size((f64::from(self.at.0), f64::from(self.at.1)), (f64::from(self.size.0), f64::from(self.size.1)))
    }
}

/// What the window shows, kept while things move in it, so that only what changed has to be drawn.
struct Kept {
    texture: wgpu::Texture,
    /// It is what the window shows now.
    good: bool,
    /// When something moved last.
    moved: Instant,
}

/// Frames that follow each other so soon are something that moves.
const SOON: Duration = Duration::from_millis(100);
/// What is kept takes as much memory as the window. It goes after this long without anything that moves.
const FORGET: Duration = Duration::from_secs(2);

/// Draws an app onto a texture.
struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    by: By,
}

/// What a window is drawn by.
enum By {
    Card(Box<Card>),
    Processor(Box<Processor>),
}

/// The computer has no graphics card, and a program only acts as one. That is many times slower than drawing with the processor
/// right away, so this does that, and the program only puts the finished picture on the window.
struct Processor {
    /// All of the window, as it was drawn last.
    pixels: Vec<u8>,
    size: (u32, u32),
    /// Blue comes first on this window.
    blue_first: bool,
    /// The pixels are those of the last drawing.
    good: bool,
    /// The same where the window can copy them from. Giving it all of them each time takes far longer than what changed.
    texture: Option<wgpu::Texture>,
    resources: everglass_paint::vello_cpu::Resources,
}

impl Processor {
    /// Gives the part that is new.
    fn draw(&mut self, drawing: &Drawing, scale: f64, part: Option<Part>) -> Part {
        use everglass_paint::vello_cpu::{Pixmap, RenderContext};
        let all = Part { at: (0, 0), size: self.size };
        let part = part.filter(|_| self.good);
        let Part { at: (x, y), size: (wide, high) } = part.unwrap_or(all);
        let mut scene = RenderContext::new(side(wide), side(high));
        everglass_paint::paint_cpu_part(&mut scene, &mut self.resources, scale, drawing, part.map(|p| p.rect()));
        let mut drawn = Pixmap::new(side(wide), side(high));
        scene.flush();
        scene.render(&mut drawn, &mut self.resources);
        // A part may reach past the window's end.
        let new = Part { at: (x, y), size: (wide.min(self.size.0 - x), high.min(self.size.1 - y)) };
        let long = new.size.0 as usize * 4;
        let rows = self.pixels.chunks_exact_mut(self.size.0 as usize * 4).skip(y as usize);
        for (row, new) in rows.zip(drawn.data_as_u8_slice().chunks_exact(wide as usize * 4)) {
            let row = &mut row[x as usize * 4..][..long];
            row.copy_from_slice(&new[..long]);
            if self.blue_first {
                row.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
            }
        }
        self.good = true;
        new
    }
}

/// Draws with the graphics card.
struct Card {
    renderer: Renderer,
    resources: Resources,
    scene: Scene,
    /// The same for a part of the window.
    small: Option<Small>,
    /// Pictures on the graphics card, and how many frames ago each was last shown.
    pictures: HashMap<u64, OnCard>,
}

/// A part of the window is drawn as if the window were only that large, and then put in its place. Many cards take all of what
/// they draw on into their own memory and put it back, however little is drawn there.
struct Small {
    scene: Scene,
    size: (u32, u32),
    texture: wgpu::Texture,
}

impl Small {
    fn new(device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self { scene: Scene::new(side(size.0), side(size.1)), size, texture }
    }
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

/// Whether this is a program that acts as a graphics card.
fn acts(adapter: &wgpu::Adapter) -> bool {
    adapter.get_info().device_type == wgpu::DeviceType::Cpu
}

impl Painter {
    fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat, width: u32, height: u32, by_card: bool) -> Result<Self, Error> {
        let (device, queue) = Self::device(adapter)?;
        Ok(Self::with(device, queue, format, width, height, by_card))
    }

    fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), Error> {
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| Error::new("The graphics card could not be opened", e))
    }

    fn with(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32, by_card: bool) -> Self {
        let by = if by_card {
            By::Card(Box::new(Card::new(&device, &queue, format, width, height)))
        } else {
            let blue_first = format == wgpu::TextureFormat::Bgra8Unorm;
            let resources = everglass_paint::vello_cpu::Resources::new();
            By::Processor(Box::new(Processor { pixels: Vec::new(), size: (0, 0), blue_first, good: false, texture: None, resources }))
        };
        let mut new = Self { device, queue, by };
        new.resize(width, height);
        new
    }

    fn resize(&mut self, width: u32, height: u32) {
        match &mut self.by {
            By::Card(c) => c.resize(width, height),
            By::Processor(p) => {
                (p.size, p.good, p.texture) = ((width, height), false, None);
                p.pixels = vec![0; width as usize * height as usize * 4];
            }
        }
    }

    /// Draws all of it, or this part alone and leaves the rest as it is there. The processor knows what is there by itself.
    fn draw(&mut self, drawing: &Drawing, scale: f64, onto: &wgpu::Texture, part: Option<Part>) -> Result<(), Error> {
        match &mut self.by {
            By::Card(c) => c.draw(&self.device, &self.queue, drawing, scale, onto, part),
            By::Processor(p) => {
                let new = p.draw(drawing, scale, part);
                let extent = |(width, height)| wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
                let kept = p.texture.get_or_insert_with(|| {
                    self.device.create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: extent(p.size),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: onto.format(),
                        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    })
                });
                let mut to = kept.as_image_copy();
                to.origin = wgpu::Origin3d { x: new.at.0, y: new.at.1, z: 0 };
                let first = (u64::from(new.at.1) * u64::from(p.size.0) + u64::from(new.at.0)) * 4;
                let rows = wgpu::TexelCopyBufferLayout { offset: first, bytes_per_row: Some(p.size.0 * 4), rows_per_image: None };
                self.queue.write_texture(to, &p.pixels, rows, extent(new.size));
                let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                commands.copy_texture_to_texture(kept.as_image_copy(), onto.as_image_copy(), onto.size());
                self.queue.submit([commands.finish()]);
                Ok(())
            }
        }
    }
}

impl Card {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32) -> Self {
        let (width, height) = (side(width), side(height));
        // Letters are drawn once and kept on one page of 8 MB. What finds no room there is drawn each time.
        let mut memory = MemorySettings::default();
        (memory.glyph_atlas_config.max_atlases, memory.glyph_atlas_config.atlas_size) = (1, (1024, 2048));
        let settings = RenderSettings::default().with_memory_settings(memory);
        let target = RenderTargetConfig { format, width, height };
        let (renderer, resources) = Renderer::new_with(device, queue, &target, settings);
        Self { renderer, resources, scene: Scene::new(width, height), small: None, pictures: HashMap::new() }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (side(width), side(height));
        self.scene = Scene::new(width, height);
        self.small = None;
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: &Image) -> OnCard {
        let size = wgpu::Extent3d { width: image.width(), height: image.height(), depth_or_array_layers: 1 };
        // One of a video goes where one before it was.
        let free = |p: &OnCard| p.brief && p.age > 0 && p.texture.size() == size;
        let place = image.is_brief().then(|| self.pictures.iter().find(|(_, p)| free(p)).map(|(id, _)| *id)).flatten();
        let old = place.and_then(|id| self.pictures.remove(&id)).map(|p| p.texture);
        let new = || {
            device.create_texture(&wgpu::TextureDescriptor {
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
        queue.write_texture(texture.as_image_copy(), image.pixels(), rows, size);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        OnCard { texture, view, age: 0, brief: image.is_brief() }
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        drawing: &Drawing,
        scale: f64,
        onto: &wgpu::Texture,
        part: Option<Part>,
    ) -> Result<(), Error> {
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
                    let p = self.upload(device, queue, &image);
                    let view = p.view.clone();
                    self.pictures.insert(image.id(), p);
                    view
                }
            };
            bound.insert(TextureId(image.id()), view);
        }
        let (scene, texture) = match part {
            None => {
                self.scene.reset();
                everglass_paint::paint_gpu(&mut self.scene, &mut self.resources, scale, drawing);
                (&self.scene, onto)
            }
            Some(p) => {
                let small = match &mut self.small {
                    Some(s) if s.size == p.size => s,
                    s => s.insert(Small::new(device, p.size, onto.format())),
                };
                small.scene.reset();
                everglass_paint::paint_gpu_part(&mut small.scene, &mut self.resources, scale, drawing, Some(p.rect()));
                (&small.scene, &small.texture)
            }
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // Without a depth buffer: it takes as much memory as the window itself, and little of a screen is painted over.
        let target = RenderTarget { view: &view, depth_view: None };
        self.renderer
            .render(scene, &mut self.resources, &mut commands, target, &bound, RenderOptions::default())
            .map_err(|e| Error::new("The window could not be drawn", e))?;
        if let Some(p) = part {
            let mut to = onto.as_image_copy();
            to.origin = wgpu::Origin3d { x: p.at.0, y: p.at.1, z: 0 };
            // It may reach past the window's end.
            let (width, height) = (p.size.0.min(onto.width() - p.at.0), p.size.1.min(onto.height() - p.at.1));
            commands.copy_texture_to_texture(texture.as_image_copy(), to, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
        }
        queue.submit([commands.finish()]);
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
        let painter = Painter::with(device, queue, wgpu::TextureFormat::Bgra8Unorm, 1, 1, !acts(&adapter));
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
    kept: Option<Kept>,
    /// When the last frame was drawn.
    last: Option<Instant>,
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
        // Not every card can copy onto a window. Then all of it is drawn each time.
        let copies = surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_DST;
        config.usage |= copies;
        let by_card = !acts(&adapter) || copies.is_empty() || !plain.contains(&config.format);
        let fits = |w: &Warm| config.format == wgpu::TextureFormat::Bgra8Unorm && matches!(w.painter.by, By::Card(_)) == by_card;
        let painter = match warm.filter(fits) {
            Some(mut w) => {
                w.painter.resize(config.width, config.height);
                w.painter
            }
            None => Painter::new(&adapter, config.format, config.width, config.height, by_card)?,
        };
        surface.configure(&painter.device, &config);
        Ok(Self { surface, config, painter, kept: None, last: None })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let most = self.painter.device.limits().max_texture_dimension_2d;
        (self.config.width, self.config.height) = (width.clamp(1, most), height.clamp(1, most));
        self.surface.configure(&self.painter.device, &self.config);
        self.painter.resize(self.config.width, self.config.height);
        self.kept = None;
    }

    /// Lets go of what is kept once nothing moves any more. Gives when to look again.
    pub fn rest(&mut self) -> Option<Instant> {
        let until = self.kept.as_ref()?.moved + FORGET;
        if Instant::now() < until {
            return Some(until);
        }
        self.kept = None;
        if let By::Card(c) = &mut self.painter.by {
            c.small = None;
        }
        None
    }

    /// The window's picture is kept from now on.
    fn keep(&self, moved: Instant) -> Kept {
        let texture = self.painter.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Kept { texture, good: false, moved }
    }

    /// Draws a frame. `shown` is what the window shows now, or empty when that isn't known.
    pub fn draw(&mut self, drawing: &Drawing, shown: &Drawing, scale: f64) -> Result<Frame, Error> {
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
        let now = Instant::now();
        let moves = self.last.replace(now).is_some_and(|l| now - l < SOON);
        let copies = self.config.usage.contains(wgpu::TextureUsages::COPY_DST);
        let around = if shown.is_empty() || !copies { None } else { everglass_paint::changed(shown, drawing, scale) };
        let part = around.and_then(|r| Part::of(r, self.config.width, self.config.height));
        // The processor keeps the window's picture by itself.
        let by_card = matches!(self.painter.by, By::Card(_));
        if by_card && part.is_some() && moves && self.kept.is_none() {
            self.kept = Some(self.keep(now));
        }
        match (&mut self.kept, part) {
            (Some(kept), Some(part)) => {
                if moves {
                    kept.moved = now;
                }
                self.painter.draw(drawing, scale, &kept.texture, kept.good.then_some(part))?;
                kept.good = true;
                let mut commands = self.painter.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                commands.copy_texture_to_texture(kept.texture.as_image_copy(), frame.texture.as_image_copy(), kept.texture.size());
                self.painter.queue.submit([commands.finish()]);
            }
            (None, _) if !by_card => self.painter.draw(drawing, scale, &frame.texture, part)?,
            (kept, _) => {
                if let Some(kept) = kept {
                    kept.good = false;
                }
                self.painter.draw(drawing, scale, &frame.texture, None)?;
            }
        }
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
        let texture = canvas(painter, width, height);
        painter.draw(drawing, 2.0, &texture, None).unwrap();
        pixels(painter, &texture)
    }

    fn canvas(painter: &Painter, width: u32, height: u32) -> wgpu::Texture {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        painter.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn pixels(painter: &Painter, texture: &wgpu::Texture) -> Vec<u8> {
        let (size, width, height) = (texture.size(), texture.width(), texture.height());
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
        let mut painter = Painter::new(&adapter, format, 1280, 960, true).unwrap();
        for k in 0..150 {
            app.send(());
            app.tick(f64::from(k) / 60.0);
            let drawing = app.paint(PaintMode::Screen);
            let kept = drawn(&mut painter, &drawing, 1280, 960);
            // One that has kept nothing.
            if k % 30 == 29 {
                let new = drawn(&mut Painter::new(&adapter, format, 1280, 960, true).unwrap(), &drawing, 1280, 960);
                let most = kept.iter().zip(&new).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most < Some(16), "frame {k}: {most:?}");
            }
        }
    }

    /// A box that moves over words and under glass.
    struct Slides(f32);
    impl App for Slides {
        type Msg = f32;
        fn update(&mut self, by: f32, _: &mut Cx<f32>) {
            self.0 += by;
        }
        fn view(&self, env: &Env) -> El<f32> {
            let t = &env.theme;
            let lines = (0..14).map(|i| text(format!("The quick brown fox jumps over the lazy dog, {i} times")).font_size(13.0));
            let slides = row().absolute(Some(40.0), None, None, Some(self.0)).size(60.0, 40.0).radius(9.0).fill(t.accent);
            let slides = slides.shadow(4.0, 16.0, Color::BLACK.with_alpha(0.4)).child(text("Me").bold());
            let glass =
                row().absolute(Some(60.0), None, None, Some(200.0)).size(60.0, 60.0).radius(12.0).glass(8.0).fill(t.raised.with_alpha(0.3));
            stack().w_full().h_full().fill(t.background).child(col().children(lines)).child(slides).child(glass)
        }
    }

    /// What is drawn over the frame before looks like all of it drawn anew, however often that was done.
    #[test]
    fn what_moves_leaves_nothing_behind() {
        let Ok(adapter) = pollster::block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no graphics card");
            return;
        };
        for by_card in [true, false] {
            let env = Env { size: everglass_core::Size::new(384.0, 256.0), scale: 2.0, ..Env::default() };
            let mut app = Runtime::new(Slides(0.0), env, Fonts::Bundled);
            let (width, height) = (768, 512);
            let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, by_card).unwrap();
            let shows = canvas(&painter, width, height);
            let mut old = app.paint(PaintMode::Screen);
            painter.draw(&old, 2.0, &shows, None).unwrap();
            let mut parts = 0;
            for k in 0..40 {
                app.send(if k < 30 { 11.3 } else { -25.7 });
                app.tick(f64::from(k) / 60.0);
                let new = app.paint(PaintMode::Screen);
                let part = everglass_paint::changed(&old, &new, 2.0).and_then(|r| Part::of(r, width, height));
                parts += usize::from(part.is_some());
                painter.draw(&new, 2.0, &shows, part).unwrap();
                old = new;
                if k % 8 == 7 {
                    let whole = drawn(&mut painter, &old, width, height);
                    let most = pixels(&painter, &shows).iter().zip(&whole).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(most <= Some(3), "frame {k}: {most:?}");
                }
            }
            assert!(parts > 30, "{parts}");
        }
    }

    #[test]
    fn a_part_is_never_more_than_it_saves() {
        let part = |x0, y0, x1, y1| Part::of(Rect::new(x0, y0, x1, y1), 1000, 800);
        assert_eq!(part(16.0, 32.0, 90.0, 40.0), Some(Part { at: (16, 32), size: (128, 64) }));
        // It may reach past the end, but has to begin inside.
        assert_eq!(part(960.0, 784.0, 2000.0, 1000.0), Some(Part { at: (960, 784), size: (64, 64) }));
        assert_eq!(part(1008.0, 0.0, 1100.0, 10.0), None);
        assert_eq!(part(-16.0, -16.0, 1000.0, 700.0), None);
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
        // Without a card the window shows the very same pixels, but as the system wants them: with their colours covered already.
        let mut plain = Painter::new(&adapter, format, width, height, false).unwrap();
        let same = drawn(&mut plain, &app.paint(PaintMode::Screen), width, height);
        let covered = |c: u8, a: u8| (u32::from(c) * u32::from(a) + 127) / 255;
        for (a, b) in cpu.rgba.chunks(4).zip(same.chunks(4)) {
            assert!((0..3).all(|i| covered(a[i], a[3]).abs_diff(u32::from(b[i])) <= 1) && a[3] == b[3], "{a:?} and {b:?}");
        }
        let mut painter = Painter::new(&adapter, format, width, height, true).unwrap();
        let gpu = drawn(&mut painter, &app.paint(PaintMode::Screen), width, height);
        let apart = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24);
        let off = cpu.rgba.chunks(4).zip(gpu.chunks(4)).filter(|p| apart(*p)).count();
        let share = off as f64 / f64::from(width * height);
        assert!(share < 0.002, "{:.2}% of the pixels differ", share * 100.0);
        // And it is a picture, not two blanks.
        assert!(gpu.chunks(4).any(|p| p != &gpu[..4]));
    }
}
