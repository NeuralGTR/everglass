use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// It is drawn this large: in steps, so that something that moves isn't of another size each time. Only `size` of that is
    /// used, as glass at the edge would lack what is behind it.
    room: (u32, u32),
}

impl Part {
    /// The parts in these boxes. Nothing when that is so much of the window that all of it may be drawn as well.
    fn of(around: &[Rect], width: u32, height: u32) -> Option<Vec<Self>> {
        let along = |from: f64, to: f64, long: u32| {
            let (from, to) = (from.clamp(0.0, f64::from(long)) as u32, to.clamp(0.0, f64::from(long)) as u32);
            (from, to.saturating_sub(from))
        };
        let each = around.iter().map(|r| (along(r.x0, r.x1, width), along(r.y0, r.y1, height)));
        // What is outside of the window isn't seen.
        let seen = each.filter(|((_, wide), (_, high))| *wide > 0 && *high > 0);
        let parts: Vec<Self> = seen
            .map(|((x, wide), (y, high))| Self {
                at: (x, y),
                size: (wide, high),
                room: (wide.next_multiple_of(64), high.next_multiple_of(64)),
            })
            .collect();
        let all: f64 = parts.iter().map(|p| f64::from(p.room.0) * f64::from(p.room.1)).sum();
        (all < MUCH * f64::from(width) * f64::from(height)).then_some(parts)
    }

    fn rect(&self) -> Rect {
        Rect::from_origin_size((f64::from(self.at.0), f64::from(self.at.1)), (f64::from(self.room.0), f64::from(self.room.1)))
    }
}

/// So much of the window takes the card as long as all of it: what is saved goes into putting it in its place.
const MUCH: f64 = 0.4;

/// What the window shows, kept while things move in it, so that only what changed has to be drawn.
struct Kept {
    texture: wgpu::Texture,
    /// It is what the window shows now.
    good: bool,
    /// The last frame was drawn as a whole.
    whole: bool,
    /// When something moved last.
    moved: Instant,
}

/// Frames that follow each other so soon are something that moves.
const SOON: Duration = Duration::from_millis(100);
/// What is kept takes as much memory as the window. It goes after this long without anything that moves.
const FORGET: Duration = Duration::from_secs(2);

/// A frame that the card isn't done with after this long is late. Alone, one takes a few milliseconds.
const LATE: Duration = Duration::from_millis(8);
/// How long the other way of drawing is kept before this one is tried again.
const STAYS: Duration = Duration::from_secs(10);
/// The first frames after a change wait for those before them, which says nothing about the new way.
const SETTLES: Duration = Duration::from_millis(500);

/// Whether a small change is drawn on its own or with all of the window.
///
/// Alone, the small part is less work. But it is copied twice on its way to the window, and beside a program that gives the card
/// long work, such as a language model, each copy waits until a piece of that is done. All of the window, drawn in one go, hardly
/// waits. So when frames come late one way, the other is taken for a while.
#[derive(Default)]
struct Pace {
    whole: bool,
    /// How many frames in a row were late.
    late: u32,
    /// It stays as it is until then.
    until: Option<Instant>,
    /// No frame is watched before that.
    settled: Option<Instant>,
    /// The frame that is watched: when it was handed over, and whether the card is done with it.
    sent: Option<(Instant, Arc<AtomicBool>)>,
}

impl Pace {
    /// Says whether all of the window is to be drawn now.
    fn whole(&mut self, now: Instant) -> bool {
        if let Some((at, done)) = &self.sent {
            if done.load(Ordering::Relaxed) {
                (self.sent, self.late) = (None, 0);
            } else if now.saturating_duration_since(*at) >= LATE {
                (self.sent, self.late) = (None, self.late + 1);
            }
        }
        let over = self.until.is_none_or(|t| t <= now);
        // Where all of it comes late too, it was no help.
        if self.late >= 2 && (self.whole || over) {
            *self = Self { whole: !self.whole, until: Some(now + STAYS), settled: Some(now + SETTLES), ..Self::default() };
        } else if self.whole && over {
            *self = Self::default();
        }
        self.whole
    }
}

/// Draws an app onto a texture.
pub(crate) struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    by: By,
    kept: Option<Kept>,
    pace: Pace,
    /// When the last frame was drawn.
    last: Option<Instant>,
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
    /// Draws all of it, or a part.
    fn draw(&mut self, drawing: &Drawing, scale: f64, part: Option<Part>) {
        use everglass_paint::vello_cpu::{Pixmap, RenderContext};
        let Part { at: (x, y), size, room: (wide, high) } = part.unwrap_or(Part { at: (0, 0), size: self.size, room: self.size });
        let mut scene = RenderContext::new(side(wide), side(high));
        everglass_paint::paint_cpu_part(&mut scene, &mut self.resources, scale, drawing, part.map(|p| p.rect()));
        let mut drawn = Pixmap::new(side(wide), side(high));
        scene.flush();
        scene.render(&mut drawn, &mut self.resources);
        let long = size.0 as usize * 4;
        let rows = self.pixels.chunks_exact_mut(self.size.0 as usize * 4).skip(y as usize).take(size.1 as usize);
        for (row, new) in rows.zip(drawn.data_as_u8_slice().chunks_exact(wide as usize * 4)) {
            let row = &mut row[x as usize * 4..][..long];
            row.copy_from_slice(&new[..long]);
            if self.blue_first {
                row.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
            }
        }
    }
}

/// Draws with the graphics card.
struct Card {
    renderer: Renderer,
    resources: Resources,
    scene: Scene,
    /// The same for each part of the window that is drawn on its own.
    small: Vec<Small>,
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
    /// It is shown for a moment only.
    brief: bool,
    /// It was made here, so its place can be taken by the next one of its size.
    ours: bool,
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

    pub(crate) fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), Error> {
        crate::shared::device(adapter, |required_features| {
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features,
                required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            }))
            .map_err(|e| Error::new("The graphics card could not be opened", e))
        })
    }

    fn with(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32, by_card: bool) -> Self {
        let by = if by_card {
            By::Card(Box::new(Card::new(&device, &queue, format, width, height)))
        } else {
            let blue_first = format == wgpu::TextureFormat::Bgra8Unorm;
            let resources = everglass_paint::vello_cpu::Resources::new();
            By::Processor(Box::new(Processor { pixels: Vec::new(), size: (0, 0), blue_first, good: false, texture: None, resources }))
        };
        let mut new = Self { device, queue, by, kept: None, pace: Pace::default(), last: None };
        new.resize(width, height);
        new
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.kept = None;
        match &mut self.by {
            By::Card(c) => c.resize(width, height),
            By::Processor(p) => {
                (p.size, p.good, p.texture) = ((width, height), false, None);
                p.pixels = vec![0; width as usize * height as usize * 4];
            }
        }
    }

    /// Lets go of what is kept once nothing moves any more. Gives when to look again.
    fn rest(&mut self, now: Instant) -> Option<Instant> {
        let until = self.kept.as_ref()?.moved + FORGET;
        if now < until {
            return Some(until);
        }
        self.forget();
        None
    }

    fn forget(&mut self) {
        self.kept = None;
        if let By::Card(c) = &mut self.by {
            c.small.clear();
        }
    }

    /// Watches how long the card takes for what was handed over last, unless it still watches another frame.
    fn watch(&mut self, now: Instant) {
        if self.pace.sent.is_none() && self.pace.settled.is_none_or(|t| t <= now) {
            let done = Arc::new(AtomicBool::new(false));
            self.pace.sent = Some((now, done.clone()));
            self.queue.on_submitted_work_done(move || done.store(true, Ordering::Relaxed));
        }
    }

    /// The window's picture is kept from now on.
    fn keep(&self, like: &wgpu::Texture, moved: Instant) -> Kept {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: like.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: like.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Kept { texture, good: false, whole: false, moved }
    }

    /// Draws a frame onto a window that holds nothing yet. `shown` is the frame before, when it can be used.
    fn show(&mut self, drawing: &Drawing, shown: Option<&Drawing>, scale: f64, onto: &wgpu::Texture, now: Instant) -> Result<(), Error> {
        let moves = self.last.replace(now).is_some_and(|l| now - l < SOON);
        let parts = shown.and_then(|s| Part::of(&everglass_paint::changed(s, drawing, scale), onto.width(), onto.height()));
        let parts = parts.as_deref();
        // The processor keeps the window's picture by itself.
        if matches!(self.by, By::Processor(_)) {
            return self.draw(drawing, scale, onto, parts);
        }
        if parts.is_some() && moves {
            // Only this tells what the card has done since.
            let _ = self.device.poll(wgpu::PollType::Poll);
            if self.pace.whole(now) {
                self.forget();
                self.draw(drawing, scale, onto, None)?;
                self.watch(now);
                return Ok(());
            }
        }
        if parts.is_some() && moves && self.kept.is_none() {
            self.kept = Some(self.keep(onto, now));
        }
        let Some(mut kept) = self.kept.take() else { return self.draw(drawing, scale, onto, None) };
        if parts.is_some() && moves {
            kept.moved = now;
        }
        // One whole frame between others that aren't, such as a chat that got another line, is kept as well. When all of them are,
        // as while something is scrolled, that would be work for nothing.
        let good = kept.good;
        kept.good = parts.is_some() || (kept.good && !kept.whole);
        if kept.good {
            self.draw(drawing, scale, &kept.texture, parts.filter(|_| good))?;
            let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            commands.copy_texture_to_texture(kept.texture.as_image_copy(), onto.as_image_copy(), kept.texture.size());
            self.queue.submit([commands.finish()]);
        } else {
            self.draw(drawing, scale, onto, None)?;
        }
        kept.whole = parts.is_none();
        self.kept = Some(kept);
        if parts.is_some() && moves {
            self.watch(now);
        }
        Ok(())
    }

    /// Draws all of it, or these parts alone and leaves the rest as it is there. The processor knows what is there by itself.
    fn draw(&mut self, drawing: &Drawing, scale: f64, onto: &wgpu::Texture, parts: Option<&[Part]>) -> Result<(), Error> {
        match &mut self.by {
            By::Card(c) => c.draw(&self.device, &self.queue, drawing, scale, onto, parts),
            By::Processor(p) => {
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
                let kept = kept.clone();
                let good = std::mem::replace(&mut p.good, true);
                let mut put = |part: Option<Part>| {
                    p.draw(drawing, scale, part);
                    let (at, size) = part.map_or(((0, 0), p.size), |p| (p.at, p.size));
                    let mut to = kept.as_image_copy();
                    to.origin = wgpu::Origin3d { x: at.0, y: at.1, z: 0 };
                    let first = (u64::from(at.1) * u64::from(p.size.0) + u64::from(at.0)) * 4;
                    let rows = wgpu::TexelCopyBufferLayout { offset: first, bytes_per_row: Some(p.size.0 * 4), rows_per_image: None };
                    self.queue.write_texture(to, &p.pixels, rows, extent(size));
                };
                match parts.filter(|_| good) {
                    Some(parts) => parts.iter().for_each(|part| put(Some(*part))),
                    None => put(None),
                }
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
        Self { renderer, resources, scene: Scene::new(width, height), small: Vec::new(), pictures: HashMap::new() }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (side(width), side(height));
        self.scene = Scene::new(width, height);
        self.small.clear();
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: &Image) -> OnCard {
        // It is on this card already. No one writes there while the picture is still to be shown.
        if let Some(texture) = image.is_shared().and_then(|s| crate::shared::texture(device, s)) {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            return OnCard { texture, view, age: 0, brief: true, ours: false };
        }
        let size = wgpu::Extent3d { width: image.width(), height: image.height(), depth_or_array_layers: 1 };
        // One of a video goes where one before it was.
        let free = |p: &OnCard| p.brief && p.ours && p.age > 0 && p.texture.size() == size;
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
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let rows = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width() * 4), rows_per_image: None };
        queue.write_texture(texture.as_image_copy(), image.pixels(), rows, size);
        OnCard { texture, view, age: 0, brief: image.is_brief(), ours: true }
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        drawing: &Drawing,
        scale: f64,
        onto: &wgpu::Texture,
        parts: Option<&[Part]>,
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
        let mut put = |scene: &Scene, resources: &mut Resources, texture: &wgpu::Texture, part: Option<&Part>| {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            // Without a depth buffer: it takes as much memory as the window itself, and little of a screen is painted over.
            let target = RenderTarget { view: &view, depth_view: None };
            self.renderer
                .render(scene, resources, &mut commands, target, &bound, RenderOptions::default())
                .map_err(|e| Error::new("The window could not be drawn", e))?;
            if let Some(p) = part {
                let mut to = onto.as_image_copy();
                to.origin = wgpu::Origin3d { x: p.at.0, y: p.at.1, z: 0 };
                let size = wgpu::Extent3d { width: p.size.0, height: p.size.1, depth_or_array_layers: 1 };
                commands.copy_texture_to_texture(texture.as_image_copy(), to, size);
            }
            // Each on its own, as the next one is drawn with the same memory.
            queue.submit([commands.finish()]);
            Ok(())
        };
        let Some(parts) = parts else {
            self.scene.reset();
            everglass_paint::paint_gpu(&mut self.scene, &mut self.resources, scale, drawing);
            return put(&self.scene, &mut self.resources, onto, None);
        };
        for (k, p) in parts.iter().enumerate() {
            // The same thing is mostly at the same place among them from frame to frame.
            if self.small.get(k).is_none_or(|s| s.size != p.room) {
                let new = Small::new(device, p.room, onto.format());
                self.small.splice(k..(k + 1).min(self.small.len()), [new]);
            }
            let small = &mut self.small[k];
            small.scene.reset();
            everglass_paint::paint_gpu_part(&mut small.scene, &mut self.resources, scale, drawing, Some(p.rect()));
            put(&small.scene, &mut self.resources, &small.texture, Some(p))?;
        }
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
        let instance = crate::shared::instance();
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
}

impl Gpu {
    /// `clear` is for a window whose app leaves parts of it empty, so that what is behind it is seen.
    pub fn new(window: Arc<Window>, clear: bool) -> Result<Self, Error> {
        let size = window.inner_size();
        let warm = WARM.lock().ok().and_then(|mut w| w.take()).and_then(|w| w.join().ok().flatten());
        let instance = warm.as_ref().map_or_else(crate::shared::instance, |w| w.instance.clone());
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
        // What is drawn has its colours multiplied already, which is what macOS takes for either name.
        let ways = surface.get_capabilities(&adapter).alpha_modes;
        let mix = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied];
        if let Some(a) = mix.into_iter().find(|a| clear && ways.contains(a)) {
            config.alpha_mode = a;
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
        Ok(Self { surface, config, painter })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let most = self.painter.device.limits().max_texture_dimension_2d;
        (self.config.width, self.config.height) = (width.clamp(1, most), height.clamp(1, most));
        self.surface.configure(&self.painter.device, &self.config);
        self.painter.resize(self.config.width, self.config.height);
    }

    /// Lets go of what is kept once nothing moves any more. Gives when to look again.
    pub fn rest(&mut self) -> Option<Instant> {
        self.painter.rest(Instant::now())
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
        // Not every window can be copied onto.
        let shown = Some(shown).filter(|s| !s.is_empty() && self.config.usage.contains(wgpu::TextureUsages::COPY_DST));
        self.painter.show(drawing, shown, scale, &frame.texture, Instant::now())?;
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
                        .child(row().size(40.0, 44.0).radius(10.0).fill(t.raised).desktop_fill(t.accent.with_alpha(0.4)))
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
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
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
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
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
                let part = Part::of(&everglass_paint::changed(&old, &new, 2.0), width, height);
                parts += usize::from(part.is_some());
                painter.draw(&new, 2.0, &shows, part.as_deref()).unwrap();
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

    /// A dot that pulses in a list at the side, while an answer is written at the bottom of a chat.
    struct Writes(usize);
    impl App for Writes {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {
            self.0 += 1;
        }
        fn view(&self, env: &Env) -> El<()> {
            const WORDS: &str = "The ferry leaves at seven and comes back when the harbor lights are on. Nobody had watered the tomatoes, ";
            let t = &env.theme;
            let dot = |i: usize| t.accent.with_alpha(if i == 1 { 0.3 + (self.0 % 30) as f32 / 50.0 } else { 0.3 });
            let rows = (0..18).map(|i| {
                let row = row().h(30.0).fixed().gap(8.0).child(row().size(8.0, 8.0).radius(4.0).fill(dot(i)));
                row.child(text(format!("A talk about the harbor, {i}")).font_size(13.0))
            });
            let side = col().w(240.0).fixed().p(12.0).fill(t.raised).children(rows);
            let said = (0..7).map(|i| text(format!("{i}. {}", WORDS.repeat(4))).font_size(14.0));
            // It never gets another line, which would move all the rest.
            let answer = text(&WORDS[..20 + self.0 % 60]).font_size(14.0);
            let field = row().h(48.0).fixed().radius(12.0).border(1.0, t.border).fill(t.raised);
            let chat = col().grow().p(24.0).gap(14.0).children(said).child(answer).child(field);
            row().w_full().h_full().fill(t.background).child(side).child(chat)
        }
    }

    /// Two late frames in a row change the way, for a while. Where the other one is late as well, it goes back.
    #[test]
    fn frames_that_come_late_are_drawn_another_way() {
        let begin = Instant::now();
        let at = |ms: u64| begin + Duration::from_millis(ms);
        let sent = |p: &mut Pace, ms: u64, done: bool| p.sent = Some((at(ms), Arc::new(AtomicBool::new(done))));
        let mut p = Pace::default();
        assert!(!p.whole(at(0)));
        // One late frame can be anything.
        sent(&mut p, 0, false);
        assert!(!p.whole(at(16)));
        sent(&mut p, 16, true);
        assert!(!p.whole(at(32)));
        // Too soon to tell.
        sent(&mut p, 32, false);
        assert!(!p.whole(at(36)) && p.sent.is_some());
        assert!(!p.whole(at(48)));
        sent(&mut p, 48, false);
        assert!(p.whole(at(64)));
        // What was handed over before is still on its way.
        assert_eq!(p.settled, Some(at(64) + SETTLES));
        // It stays so while that comes in time, and then tries the first way again.
        sent(&mut p, 64, true);
        assert!(p.whole(at(80)) && p.whole(at(10_000)));
        assert!(!p.whole(at(10_100)));
        for ms in [10_100, 10_116] {
            sent(&mut p, ms, false);
            p.whole(at(ms + 16));
        }
        assert!(p.whole);
        // All of the window is late as well: back, and no other try for a while.
        for ms in [10_132, 10_148, 10_164, 10_180] {
            sent(&mut p, ms, false);
            p.whole(at(ms + 16));
        }
        assert!(!p.whole);
        sent(&mut p, 20_200, false);
        assert!(p.whole(at(20_216)));
    }

    /// The window shows the same as when all of it were drawn each time: with two things that change far apart, a whole frame here
    /// and there, two of them in a row, after a rest, and while the card is late.
    #[test]
    fn the_window_shows_every_frame_as_it_is() {
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("skipped: no graphics card");
            return;
        };
        let (width, height) = (1024, 704);
        for by_card in [true, false] {
            let env = Env { size: everglass_core::Size::new(512.0, 352.0), scale: 2.0, ..Env::default() };
            let mut app = Runtime::new(Writes(0), env, Fonts::Bundled);
            let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, by_card).unwrap();
            let mut fresh = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, by_card).unwrap();
            let (mut old, mut now) = (None, Instant::now());
            for k in 0..36 {
                app.send(());
                app.tick(f64::from(k) / 60.0);
                now += Duration::from_millis(16);
                if [9, 17, 18, 19, 27].contains(&k) {
                    app.set_env(Env { dark: !app.env().dark, ..app.env().clone() });
                }
                if k == 30 || k == 33 {
                    painter.pace = Pace { whole: k == 30, until: Some(now + STAYS), ..Pace::default() };
                }
                if k == 24 {
                    now += FORGET;
                    assert!(painter.rest(now).is_none());
                }
                let new = app.paint(PaintMode::Screen);
                // What a window hands out holds anything.
                let window = canvas(&painter, width, height);
                painter.show(&new, old.as_ref(), 2.0, &window, now).unwrap();
                let whole = drawn(&mut fresh, &new, width, height);
                let most = pixels(&painter, &window).iter().zip(&whole).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most <= Some(3), "frame {k}: {most:?}");
                old = Some(new);
            }
        }
    }

    /// How long a frame takes, from its drawing until the card is done. `docs/speed.md` says how it was used.
    #[test]
    #[ignore = "it measures, and needs a graphics card and a release build"]
    fn the_cost_of_a_frame() {
        let adapter = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        let (width, height) = (2048, 1408);
        let env = Env { size: everglass_core::Size::new(1024.0, 704.0), scale: 2.0, ..Env::default() };
        let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, true).unwrap();
        let window = canvas(&painter, width, height);
        // Every so many frames, all of the window is another.
        for whole in [usize::MAX, 10, 1] {
            let mut app = Runtime::new(Writes(0), env.clone(), Fonts::Bundled);
            let mut old = app.paint(PaintMode::Screen);
            let mut all = Vec::new();
            for k in 1..460_usize {
                app.send(());
                app.tick(k as f64 / 120.0);
                if k.is_multiple_of(whole) {
                    app.set_env(Env { dark: !app.env().dark, ..app.env().clone() });
                }
                let new = app.paint(PaintMode::Screen);
                let start = Instant::now();
                painter.show(&new, Some(&old), 2.0, &window, start).unwrap();
                let handed = start.elapsed();
                painter.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                all.push((handed.as_secs_f64() * 1000.0, start.elapsed().as_secs_f64() * 1000.0));
                old = new;
                std::thread::sleep(Duration::from_millis(4));
            }
            let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
            let sorted = |of: fn(&(f64, f64)) -> f64| {
                let mut v: Vec<f64> = all[60..].iter().map(of).collect();
                v.sort_by(f64::total_cmp);
                v
            };
            let (processor, done) = (sorted(|a| a.0), sorted(|a| a.1));
            let half = processor.len() / 2;
            let every = if whole == usize::MAX { "never".into() } else { format!("every {whole}") };
            println!(
                "all changes {every:>8}: processor {:.2} (mean {:.2}), until done {:.2} (mean {:.2}) ms",
                processor[half],
                mean(&processor),
                done[half],
                mean(&done),
            );
        }
    }

    /// Settings: a list at the side and a long page beside it.
    struct Settings(f32);
    impl App for Settings {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {}
        fn view(&self, env: &Env) -> El<()> {
            let t = &env.theme;
            let side = (0..14).map(|i| row().h(32.0).fixed().px(10.0).radius(8.0).child(text(format!("Part {i}")).font_size(13.0)));
            let side = col().w(220.0).fixed().p(12.0).gap(4.0).fill(t.raised).children(side);
            let cards = (0..60).map(|i| {
                let words = text("What this does, and what it costs, in a sentence or two that go on to the next line of the card.");
                let head = row().gap(12.0).child(text(format!("A setting, {i}")).bold().grow());
                let head = head.child(row().size(36.0, 20.0).radius(10.0).fill(t.accent).shadow(1.0, 4.0, Color::BLACK.with_alpha(0.2)));
                let card = col().fixed().p(16.0).gap(6.0).radius(12.0).border(1.0, t.border).fill(t.raised);
                card.child(head).child(words.font_size(13.0).color(t.muted))
            });
            let page = col().w(self.0).fixed().scroll().p(24.0).gap(12.0).children(cards);
            row().w_full().h_full().align(everglass_core::Align::Stretch).fill(t.background).child(side).child(page)
        }
    }

    /// How long frames of a page that is scrolled wait, 120 a second, with as many on their way at once as a window has. Another
    /// program can give the card work meanwhile. `BESIDE=8x1` is eight seconds with one on its way.
    #[test]
    #[ignore = "it measures, and needs a graphics card and a release build"]
    fn the_wait_of_a_scrolled_frame() {
        use everglass_core::{Input, Point, Vec2, WheelUnit};
        use std::sync::mpsc::{channel, sync_channel};
        let asked = std::env::var("BESIDE").unwrap_or_else(|_| "8x2".into());
        let (seconds, flight) = asked.split_once('x').map(|(s, f)| (s.parse::<f64>().unwrap(), f.parse::<usize>().unwrap())).unwrap();
        // How wide the page is, of 1280, and whether all of the window is drawn even when only a part changes.
        let part = std::env::var("PART").ok().map(|p| p.parse::<f32>().unwrap());
        let all = std::env::var_os("ALL").is_some();
        let adapter = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        let (width, height) = (2560, 1600);
        let env = Env { size: everglass_core::Size::new(1280.0, 800.0), scale: 2.0, ..Env::default() };
        let mut app = Runtime::new(Settings(part.unwrap_or(1060.0)), env, Fonts::Bundled);
        let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, true).unwrap();
        let windows: Vec<_> = (0..=flight).map(|_| canvas(&painter, width, height)).collect();
        // Each of these is a place in the queue; a frame gives its own back once the card is done with it.
        let (free, place) = sync_channel(flight);
        (0..flight).for_each(|_| free.send(()).unwrap());
        let (submitted, waits) = channel::<(wgpu::SubmissionIndex, Instant)>();
        let device = painter.device.clone();
        let watcher = std::thread::spawn(move || {
            let mut done = Vec::new();
            for (index, since) in waits {
                device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: None }).unwrap();
                done.push(since.elapsed().as_secs_f64() * 1000.0);
                let _ = free.send(());
            }
            done
        });
        let (mut app_took, mut handing, mut held) = (Vec::new(), Vec::new(), Vec::new());
        let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
        let mut old = app.paint(PaintMode::Screen);
        let begin = Instant::now();
        let (mut k, mut down, mut still) = (0_u64, 1.0, 0);
        while begin.elapsed().as_secs_f64() < seconds {
            // The next time the screen shows something.
            k = (begin.elapsed().as_secs_f64() * 120.0) as u64 + 1;
            std::thread::sleep((begin + Duration::from_secs_f64(k as f64 / 120.0)).saturating_duration_since(Instant::now()));
            let start = Instant::now();
            place.recv().unwrap();
            held.push(ms(start));
            let start = Instant::now();
            app.handle(Input::Wheel { at: Point::new(400.0, 400.0), by: Vec2::new(0.0, 14.0 * down), unit: WheelUnit::Pixels });
            app.tick(k as f64 / 120.0);
            let new = app.paint(PaintMode::Screen);
            if new == old {
                down = -down;
                still += 1;
            }
            app_took.push(ms(start));
            let start = Instant::now();
            painter.show(&new, (!all).then_some(&old), 2.0, &windows[handing.len() % windows.len()], start).unwrap();
            submitted.send((painter.queue.submit([]), start)).unwrap();
            handing.push(ms(start));
            old = new;
        }
        drop(submitted);
        let done = watcher.join().unwrap();
        // Only at the ends of the page is a frame like the one before.
        assert!(still < 2 + handing.len() / 50, "{still} of {} didn't scroll", handing.len());
        let line = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            format!("{:.1} / {:.1} / {:.1}", v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1])
        };
        println!(
            "{flight} on their way: {:.0} of {k} frames, {:.0} a second. Middle / 95 of 100 / most, in ms: until done {}, held up {}, app {}, handing over {}",
            done.len(),
            done.len() as f64 / seconds,
            line(done),
            line(held),
            line(app_took),
            line(handing),
        );
    }

    struct Shows(everglass_core::Live);

    impl everglass_core::App for Shows {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut everglass_core::Cx<()>) {}
        fn view(&self, _: &Env) -> everglass_core::El<()> {
            everglass_core::live_view(&self.0).label("Another program").grow()
        }
    }

    /// The same for the picture of another program, that comes through a pipe 60 times a second. `LIVE=2000x1400x300` says how
    /// large it is and how many there are. `docs/speed.md` says how it was used.
    #[test]
    #[ignore = "it measures, and needs a graphics card and a release build"]
    fn the_cost_of_a_live_picture() {
        use everglass_core::{Frame, Live, Order};
        let asked = std::env::var("LIVE").unwrap_or_else(|_| "2000x1400x300".into());
        let n: Vec<u32> = asked.split('x').map(|n| n.parse().unwrap()).collect();
        let (width, height, many) = (n[0], n[1], u64::from(n[2]));
        let adapter = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        let size = everglass_core::Size::new(f64::from(width) / 2.0, f64::from(height) / 2.0);
        let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, true).unwrap();
        let window = canvas(&painter, width, height);
        let (live, feed) = Live::new();
        let mut app = Runtime::new(Shows(live.clone()), Env { size, scale: 2.0, ..Env::default() }, Fonts::Bundled);
        let mut old = app.paint(PaintMode::Screen);
        let stride = width as usize * 4;
        let pictures: Vec<Vec<u8>> =
            (0..2_u8).map(|k| (0..stride * height as usize).map(|i| (i % 251) as u8 ^ k.wrapping_mul(85)).collect()).collect();
        let (from, mut to) = std::io::pipe().unwrap();
        let reader = std::thread::spawn(move || feed.read(from));
        let mut all = [const { Vec::new() }; 4];
        let begin = Instant::now();
        for k in 0..many {
            std::thread::sleep((begin + Duration::from_micros(16_667 * k)).saturating_duration_since(Instant::now()));
            let bytes = &pictures[k as usize % 2];
            let start = Instant::now();
            Frame::write(&mut to, width, height, stride, Order::Bgra, bytes).unwrap();
            while live.pictures() <= k {
                std::thread::sleep(Duration::from_micros(50));
            }
            all[1].push(start.elapsed());
            app.tick(begin.elapsed().as_secs_f64());
            let new = app.paint(PaintMode::Screen);
            let start = Instant::now();
            painter.show(&new, Some(&old), 2.0, &window, start).unwrap();
            all[2].push(start.elapsed());
            painter.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            all[3].push(start.elapsed());
            old = new;
        }
        println!("{asked} took {:.2} s", begin.elapsed().as_secs_f64());
        drop(to);
        reader.join().unwrap().unwrap();
        for bytes in pictures.iter().cycle().take(20) {
            let start = Instant::now();
            Frame::pixels(width, height, stride, Order::Bgra, bytes).unwrap();
            all[0].push(start.elapsed());
        }
        for (mut v, what) in all.into_iter().zip(["copied", "through the pipe and copied", "handed to the card", "until the card is done"])
        {
            v.sort();
            if let Some(half) = v.get(v.len() / 2) {
                println!(
                    "{asked} {what}: {:.2} ms, slowest of twenty {:.2}",
                    half.as_secs_f64() * 1e3,
                    v[v.len() * 19 / 20].as_secs_f64() * 1e3
                );
            }
        }
    }

    /// One picture from this program to itself, through shared memory.
    #[cfg(all(feature = "shared", target_os = "macos"))]
    fn through(port: &crate::shared::Port, to: &everglass_macos::Sender, picture: &everglass_macos::Surface) -> everglass_core::Frame {
        let wait = Duration::from_secs(10);
        to.send(picture, 5, wait).unwrap();
        let (frame, number) = port.receive(std::process::id(), wait).unwrap().unwrap();
        assert_eq!(number, 5);
        frame
    }

    #[cfg(all(feature = "shared", target_os = "macos"))]
    #[test]
    fn a_picture_from_shared_memory_looks_like_its_pixels() {
        use everglass_core::{Frame, Live, Order};
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let (width, height) = (192_u32, 90_u32);
        let port = crate::shared::Port::open().unwrap();
        let to = everglass_macos::Sender::find(port.name()).unwrap();
        // No row and no column is like another, and the alpha bytes are anything.
        let bytes = |k: u32| -> Vec<u8> {
            (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, ((x + y) * 3 + k) as u8, (x * y) as u8])).collect()
        };
        let size = everglass_core::Size::new(f64::from(width) / 2.0, f64::from(height) / 2.0);
        for by_card in [true, false] {
            let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, by_card).unwrap();
            // Several, as the later ones go where those before them were.
            for k in 0..6 {
                let bytes = bytes(k * 40);
                let mut look = |frame: Frame| {
                    let (live, feed) = Live::new();
                    let mut app = Runtime::new(Shows(live), Env { size, scale: 2.0, ..Env::default() }, Fonts::Bundled);
                    feed.show(frame);
                    app.tick(0.0);
                    drawn(&mut painter, &app.paint(PaintMode::Screen), width, height)
                };
                let shared = look(through(&port, &to, &everglass_macos::Surface::new(width, height, &bytes).unwrap()));
                let plain = look(Frame::pixels(width, height, width as usize * 4, Order::Bgra, &bytes).unwrap());
                assert!(shared == plain, "picture {k}, by the card: {by_card}");
                assert_eq!(plain[..4], [(k * 40) as u8, 0, 0, 255]);
            }
        }
    }

    #[cfg(all(feature = "shared", target_os = "macos"))]
    #[test]
    fn a_picture_from_shared_memory_stays_as_it_came() {
        use everglass_core::Live;
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let port = crate::shared::Port::open().unwrap();
        let to = everglass_macos::Sender::find(port.name()).unwrap();
        // More than are kept to be used again, and the card puts gaps between rows this short.
        let all: Vec<Live> = (0..9_u8)
            .map(|k| {
                let (live, feed) = Live::new();
                let picture = everglass_macos::Surface::new(3, 2, &[k, 20, 30, 7].repeat(6)).unwrap();
                feed.show(through(&port, &to, &picture));
                live
            })
            .collect();
        let look = |live: &Live| live.picture().unwrap();
        for (k, live) in all.iter().enumerate() {
            assert_eq!(***look(live).pixels(), [30, 20, k as u8, 255].repeat(6));
        }
        // A window that has the graphics card for itself takes the pixels.
        let shared = look(&all[0]);
        let (own, _) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        assert!(crate::shared::texture(&own, shared.is_shared().unwrap()).is_none());
        let (one, _) = Painter::device(&adapter).unwrap();
        assert!(crate::shared::texture(&one, shared.is_shared().unwrap()).is_some());
    }

    /// As `the_cost_of_a_live_picture`, through shared memory.
    #[cfg(all(feature = "shared", target_os = "macos"))]
    #[test]
    #[ignore = "it measures, and needs a graphics card and a release build"]
    fn the_cost_of_a_shared_picture() {
        use everglass_core::Live;
        let asked = std::env::var("LIVE").unwrap_or_else(|_| "2000x1400x300".into());
        let n: Vec<u32> = asked.split('x').map(|n| n.parse().unwrap()).collect();
        let (width, height, many) = (n[0], n[1], u64::from(n[2]));
        let adapter = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
        let size = everglass_core::Size::new(f64::from(width) / 2.0, f64::from(height) / 2.0);
        let mut painter = Painter::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, width, height, true).unwrap();
        let window = canvas(&painter, width, height);
        let (live, feed) = Live::new();
        let mut app = Runtime::new(Shows(live), Env { size, scale: 2.0, ..Env::default() }, Fonts::Bundled);
        let mut old = app.paint(PaintMode::Screen);
        let long = width as usize * height as usize * 4;
        let pictures = [0, 85_u8].map(|k| {
            let bytes: Vec<u8> = (0..long).map(|i| (i % 251) as u8 ^ k).collect();
            everglass_macos::Surface::new(width, height, &bytes).unwrap()
        });
        let port = crate::shared::Port::open().unwrap();
        let to = everglass_macos::Sender::find(port.name()).unwrap();
        let mut all = [const { Vec::new() }; 3];
        let begin = Instant::now();
        for k in 0..many {
            std::thread::sleep((begin + Duration::from_micros(16_667 * k)).saturating_duration_since(Instant::now()));
            let start = Instant::now();
            feed.show(through(&port, &to, &pictures[k as usize % 2]));
            all[0].push(start.elapsed());
            app.tick(begin.elapsed().as_secs_f64());
            let new = app.paint(PaintMode::Screen);
            let start = Instant::now();
            painter.show(&new, Some(&old), 2.0, &window, start).unwrap();
            all[1].push(start.elapsed());
            painter.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            all[2].push(start.elapsed());
            old = new;
        }
        println!("{asked} took {:.2} s", begin.elapsed().as_secs_f64());
        for (mut v, what) in all.into_iter().zip(["sent and copied on the card", "handed to the card", "until the card is done"]) {
            v.sort();
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            println!("{asked} {what}: {:.2} ms, slowest of twenty {:.2}", ms(v[v.len() / 2]), ms(v[v.len() * 19 / 20]));
        }
    }

    #[test]
    fn a_part_is_never_more_than_it_saves() {
        let parts = |all: &[[f64; 4]]| {
            let all: Vec<Rect> = all.iter().map(|&[x0, y0, x1, y1]| Rect::new(x0, y0, x1, y1)).collect();
            Part::of(&all, 1000, 800)
        };
        let small = Part { at: (16, 32), size: (74, 8), room: (128, 64) };
        assert_eq!(parts(&[[16.0, 32.0, 90.0, 40.0]]), Some(vec![small]));
        // It ends with the window, and what is outside isn't drawn.
        let corner = Part { at: (960, 784), size: (40, 16), room: (64, 64) };
        assert_eq!(parts(&[[16.0, 32.0, 90.0, 40.0], [960.0, 784.0, 2000.0, 1000.0]]), Some(vec![small, corner]));
        assert_eq!(parts(&[[1008.0, 0.0, 1100.0, 10.0]]), Some(vec![]));
        assert_eq!(parts(&[[-16.0, -16.0, 1000.0, 700.0]]), None);
        assert!(parts(&[[0.0, 0.0, 380.0, 700.0]]).is_some());
        assert_eq!(parts(&[[0.0, 0.0, 500.0, 700.0]]), None);
        assert_eq!(parts(&[[0.0, 0.0, 1000.0, 300.0], [0.0, 400.0, 1000.0, 700.0]]), None);
    }

    /// What a person sees in the window is what an agent sees without one.
    #[test]
    fn the_graphics_card_draws_what_the_processor_draws() {
        let Ok(adapter) = pollster::block_on(crate::shared::instance().request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            // Machines in CI may have none; the ones that do check it.
            eprintln!("skipped: no graphics card");
            return;
        };
        let env = Env { size: everglass_core::Size::new(384.0, 256.0), scale: 2.0, desktop: true, ..Env::default() };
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
        let off = same.chunks(4).zip(gpu.chunks(4)).filter(|p| apart(*p)).count();
        let share = off as f64 / f64::from(width * height);
        assert!(share < 0.002, "{:.2}% of the pixels differ", share * 100.0);
        // And it is a picture, not two blanks.
        assert!(gpu.chunks(4).any(|p| p != &gpu[..4]));
    }
}
