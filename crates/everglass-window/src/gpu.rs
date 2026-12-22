use std::sync::Arc;

use everglass_core::{Drive, PaintMode};
use everglass_paint::GpuCanvas;
use everglass_paint::vello_gpu::{
    RenderOptions, RenderSize, RenderTarget, RenderTargetConfig, Renderer, Resources, Scene, TextureBindings,
};

use winit::window::Window;

use crate::Error;

/// Draws an app onto a texture.
struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    resources: Resources,
    depth: wgpu::TextureView,
    scene: Scene,
}

fn side(v: u32) -> u16 {
    v.clamp(1, 16384) as u16
}

impl Painter {
    fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat, width: u32, height: u32) -> Result<Self, Error> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| Error::new("The graphics card could not be opened", e))?;
        let (width, height) = (side(width), side(height));
        let (renderer, resources) = Renderer::new(&device, &queue, &RenderTargetConfig { format, width, height });
        let depth = renderer.create_depth_texture_view(&RenderSize { width, height });
        Ok(Self { device, queue, renderer, resources, depth, scene: Scene::new(width, height) })
    }

    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (side(width), side(height));
        self.depth = self.renderer.create_depth_texture_view(&RenderSize { width, height });
        self.scene = Scene::new(width, height);
    }

    fn draw(&mut self, app: &mut dyn Drive, onto: &wgpu::Texture) -> Result<(), Error> {
        let scale = app.env().scale;
        self.scene.reset();
        app.paint(&mut GpuCanvas::new(&mut self.scene, &mut self.resources, scale), PaintMode::Screen);
        let view = onto.create_view(&wgpu::TextureViewDescriptor::default());
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let target = RenderTarget { view: &view, depth_view: Some(&self.depth) };
        self.renderer
            .render(&self.scene, &mut self.resources, &mut commands, target, &TextureBindings::new(), RenderOptions::default())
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

/// The graphics card's side of a window.
pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Painter,
}

impl Gpu {
    pub fn new(window: Arc<Window>) -> Result<Self, Error> {
        let size = window.inner_size();
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window).map_err(|e| Error::new("The window has no surface to draw on", e))?;
        let options = wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&options))
            .map_err(|e| Error::new("No graphics card or driver that can draw this window was found", e))?;
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| Error::new("This graphics card can't draw on this window", "no format fits both"))?;
        // Colours are blended as they are written, like everywhere else on the screen.
        let formats = surface.get_capabilities(&adapter).formats;
        let plain = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm];
        if let Some(f) = plain.into_iter().find(|f| formats.contains(f)) {
            config.format = f;
        }
        let painter = Painter::new(&adapter, config.format, config.width, config.height)?;
        surface.configure(&painter.device, &config);
        Ok(Self { surface, config, painter })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let most = self.painter.device.limits().max_texture_dimension_2d;
        (self.config.width, self.config.height) = (width.clamp(1, most), height.clamp(1, most));
        self.surface.configure(&self.painter.device, &self.config);
        self.painter.resize(self.config.width, self.config.height);
    }

    pub fn draw(&mut self, app: &mut dyn Drive) -> Result<Frame, Error> {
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
        self.painter.draw(app, &frame.texture)?;
        self.painter.queue.present(frame);
        Ok(Frame::Shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use everglass_core::{App, Color, Cx, El, Env, Fonts, Runtime, col, input, row, text};

    struct Sample;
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
                .child(row().size(200.0, 60.0).radius(16.0).fill(t.accent).shadow(4.0, 24.0, Color::from_rgba8(0, 0, 0, 90)).opacity(0.7))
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
        let mut app = Runtime::new(Sample, env, Fonts::Bundled);
        let cpu = everglass_paint::picture(&mut app, PaintMode::Screen);
        let (width, height) = (u32::from(cpu.width), u32::from(cpu.height));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut painter = Painter::new(&adapter, format, width, height).unwrap();
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = painter.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        painter.draw(&mut app, &texture).unwrap();
        // 768 pixels of 4 bytes is a multiple of the 256 a copied row has to be.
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
        let gpu = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        let apart = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24);
        let off = cpu.rgba.chunks(4).zip(gpu.chunks(4)).filter(|p| apart(*p)).count();
        let share = off as f64 / f64::from(width * height);
        assert!(share < 0.002, "{:.2}% of the pixels differ", share * 100.0);
        // And it is a picture, not two blanks.
        assert!(gpu.chunks(4).any(|p| p != &gpu[..4]));
    }
}
