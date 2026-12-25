//! The picture of another program, from memory that both programs and the graphics card share. The graphics card copies it, and
//! nothing of it goes through the processor. Where this can't be had, [`Feed::read`](everglass_core::Feed::read) takes plain
//! pixels.
//!
//! It works while the other program draws with the same graphics card as the windows of this one. All windows then share one
//! connection to the card.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use everglass_core::{Frame, Shared};

use crate::Error;
use crate::gpu::Painter;

type Opened = Result<(wgpu::Device, wgpu::Queue), Error>;

/// The graphics card as it is open for all windows and all pictures.
struct Open {
    about: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Set by this device alone, so that one that was lost says nothing about a newer one.
    lost: Arc<AtomicBool>,
}

impl Open {
    fn works(&self) -> bool {
        !self.lost.load(Ordering::Acquire)
    }
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

/// The same for all, as a device only draws on windows of its own instance.
pub(crate) fn instance() -> wgpu::Instance {
    static ONE: OnceLock<wgpu::Instance> = OnceLock::new();
    let new = || {
        let mut about = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        // Shared memory is opened with Direct3D there.
        if cfg!(target_os = "windows") {
            about.backends = wgpu::Backends::DX12;
        }
        wgpu::Instance::new(about)
    };
    ONE.get_or_init(new).clone()
}

/// The one that is open already, when it is on the same card.
pub(crate) fn device(adapter: &wgpu::Adapter, open: impl FnOnce(wgpu::Features) -> Opened) -> Opened {
    device_of(&OPEN, adapter, open)
}

fn device_of(one: &Mutex<Option<Open>>, adapter: &wgpu::Adapter, open: impl FnOnce(wgpu::Features) -> Opened) -> Opened {
    let mut one = one.lock().unwrap_or_else(|e| e.into_inner());
    let about = adapter.get_info();
    if let Some(o) = one.as_ref().filter(|o| o.about == about && o.works()) {
        return Ok((o.device.clone(), o.queue.clone()));
    }
    let wanted = if cfg!(target_os = "linux") { wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF } else { wgpu::Features::empty() };
    let (device, queue) = open(adapter.features() & wanted)?;
    // Whoever asks after it was lost gets a new one.
    let lost = Arc::new(AtomicBool::new(false));
    let tell = lost.clone();
    device.set_device_lost_callback(move |_, _| tell.store(true, Ordering::Release));
    *one = Some(Open { about, device: device.clone(), queue: queue.clone(), lost });
    Ok((device, queue))
}

/// The one that the windows have, or one that the first window will have.
fn any_device() -> Result<(wgpu::Device, wgpu::Queue), String> {
    if let Some(o) = OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|o| o.works()) {
        return Ok((o.device.clone(), o.queue.clone()));
    }
    let adapter = pollster::block_on(instance().request_adapter(&wgpu::RequestAdapterOptions::default())).map_err(|e| e.to_string())?;
    Painter::device(&adapter).map_err(|e| e.to_string())
}

/// A picture that is ours, on the graphics card.
struct Copy {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
}

/// No picture takes this long. After it, the graphics card is taken for broken.
const LONG: Duration = Duration::from_secs(5);

/// Waits until `there` was called. Windows can go on drawing with the same card meanwhile: waiting in wgpu would hold them up.
fn wait<T>(device: &wgpu::Device, ask: impl FnOnce(Box<dyn FnOnce(T) + Send>)) -> Option<T>
where
    T: Send + 'static,
{
    let (to, from) = channel();
    ask(Box::new(move |t| {
        let _ = to.send(t);
    }));
    let until = Instant::now() + LONG;
    loop {
        device.poll(wgpu::PollType::Poll).ok()?;
        match from.recv_timeout(Duration::from_micros(200)) {
            Ok(t) => return Some(t),
            Err(RecvTimeoutError::Timeout) if Instant::now() < until => {}
            Err(_) => return None,
        }
    }
}

impl Shared for Copy {
    fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }

    fn pixels(&self) -> Option<Vec<u8>> {
        let row = self.texture.width() as usize * 4;
        // As far apart as the card wants them.
        let far = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: far as u64 * u64::from(self.texture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(far as u32), rows_per_image: None };
        let to = wgpu::TexelCopyBufferInfo { buffer: &buffer, layout };
        commands.copy_texture_to_buffer(self.texture.as_image_copy(), to, self.texture.size());
        self.queue.submit([commands.finish()]);
        wait(&self.device, |there| buffer.slice(..).map_async(wgpu::MapMode::Read, there))?.ok()?;
        let bytes = buffer.slice(..).get_mapped_range().ok()?;
        Some(bytes.chunks_exact(far).flat_map(|r| &r[..row]).copied().collect())
    }
}

/// Copies pictures into memory of our own, so that the other program can use its memory again.
struct Copier {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// Those that were made, to take again what no one looks at any more.
    made: Vec<Arc<Copy>>,
}

/// So many are kept to be used again.
const MOST_MADE: usize = 4;

impl Copier {
    fn new() -> Result<Self, String> {
        let (device, queue) = any_device()?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("take.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState { module: &shader, entry_point: None, compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Self { device, queue, pipeline, made: Vec::new() })
    }

    /// Its colours stay as they are, and nothing shines through it. When this returns, the card is done.
    fn copy(&mut self, from: &wgpu::Texture) -> Result<Arc<Copy>, String> {
        self.made.retain(|m| m.texture.size() == from.size());
        // With one count, only this list has it: no picture that is still to be shown or read. What was drawn with it before
        // is done before this copy, as they are in the same queue.
        let free = self.made.iter_mut().position(|m| Arc::get_mut(m).is_some()).map(|k| self.made.swap_remove(k));
        let to = free.unwrap_or_else(|| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: from.size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            Arc::new(Copy { device: self.device.clone(), queue: self.queue.clone(), texture })
        });
        let (source, target) = (from.create_view(&Default::default()), to.texture.create_view(&Default::default()));
        let bound = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&source) }],
        });
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bound, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.queue.submit([commands.finish()]);
        wait(&self.device, |there| self.queue.on_submitted_work_done(move || there(()))).ok_or("The graphics card doesn't answer.")?;
        if self.made.len() < MOST_MADE {
            self.made.push(to.clone());
        }
        Ok(to)
    }
}

/// Opens the memory of another program on our graphics card, and copies what is in it.
fn frame(open: impl FnOnce(&wgpu::Device) -> Result<wgpu::Texture, String>) -> Result<Frame, String> {
    static COPIER: Mutex<Option<Copier>> = Mutex::new(None);
    let mut copier = COPIER.lock().unwrap_or_else(|e| e.into_inner());
    // The first window may be on another card than the one that was taken before there was a window.
    let now = any_device()?.0;
    let copier = match &mut *copier {
        Some(c) if c.device == now => c,
        c => c.insert(Copier::new()?),
    };
    let theirs = open(&copier.device)?;
    Frame::shared(copier.copy(&theirs)?)
}

/// The picture as it is on this graphics card. None when it is on another one.
pub(crate) fn texture(device: &wgpu::Device, of: &Arc<dyn Shared>) -> Option<wgpu::Texture> {
    let of: &dyn Any = &**of;
    of.downcast_ref::<Copy>().filter(|c| c.device == *device).map(|c| c.texture.clone())
}

#[cfg(target_os = "linux")]
pub use everglass_linux::Layout;
#[cfg(target_os = "linux")]
pub use linux::take;
#[cfg(target_os = "macos")]
pub use macos::Port;
#[cfg(target_os = "windows")]
pub use windows::Handles;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    /// Where another program sends its pictures to: a mach port, for the surfaces of macOS (`IOSurface`) with a byte each of
    /// blue, green, red and alpha.
    pub struct Port(everglass_macos::Port);

    impl Port {
        /// A new one, with a name that no one can guess. An error when the system gives none, as in Apple's sandbox. Then use
        /// plain pixels.
        pub fn open() -> Result<Self, String> {
            everglass_macos::Port::open().map(Self)
        }

        /// What the other program needs to find it, with `bootstrap_look_up`. It isn't a secret: whoever else sends is found
        /// out.
        pub fn name(&self) -> &str {
            self.0.name()
        }

        /// Waits so long for the next picture, and gives it with the number that came with it. None when nothing came.
        ///
        /// `from` is the number of the program that may send. The system says who sent each message, and those of others are
        /// thrown away. It has to be a program that this one started and that hasn't been waited for, as with
        /// [`Child::id`](std::process::Child::id): only then no other program can have the number.
        ///
        /// The picture is a copy that the graphics card made, so tell the other program afterwards that it can use its memory
        /// again. It has to have finished drawing before it sends. At most two pictures wait here, and then sending waits.
        pub fn receive(&self, from: u32, wait: Duration) -> Result<Option<(Frame, u64)>, String> {
            let Some(came) = self.0.receive(from, wait)? else { return Ok(None) };
            let open = |device: &wgpu::Device| came.surface.texture(device).ok_or("The graphics card doesn't take the picture.".into());
            Ok(Some((frame(open)?, came.number)))
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use super::*;

    /// The shared textures of Direct3D in a program that this one started, by the numbers of their handles.
    pub struct Handles(everglass_windows::Handles);

    impl Handles {
        /// Those of this program.
        pub fn of(child: &std::process::Child) -> Result<Self, String> {
            everglass_windows::Handles::of(child).map(Self)
        }

        /// The picture in the texture that has this handle in the other program. It has to be an NT handle, as from
        /// `CreateSharedHandle`, of a texture with a byte each of red, green, blue and alpha, or of blue, green, red and
        /// alpha. Anything else is an error, and so is a texture on another graphics card. Then use plain pixels.
        ///
        /// How the number comes here is up to you, such as through a pipe. The picture is a copy that the graphics card made,
        /// so tell the other program afterwards that it can use its memory again. It has to have finished drawing before it
        /// sends the number, and the handle stays its own to close.
        pub fn take(&self, handle: u64) -> Result<Frame, String> {
            frame(|device| self.0.texture(handle, device))
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::OwnedFd;

    use super::*;

    /// The picture in this memory of another program, a dmabuf. `layout` is what the other program says about it. An error when
    /// that can't be, or when the graphics card doesn't take it. Then use plain pixels.
    ///
    /// How the file comes here is up to you: a Unix socket can carry it. The picture is a copy that the graphics card made, so
    /// tell the other program afterwards that it can use its memory again. It has to have finished drawing before it sends.
    pub fn take(memory: OwnedFd, layout: Layout) -> Result<Frame, String> {
        frame(|device| everglass_linux::texture(device, memory, layout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A graphics card that draws nothing, so that this runs everywhere. `kind` makes it another one.
    fn card(kind: u32) -> wgpu::Adapter {
        let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
        about.backends = wgpu::Backends::NOOP;
        about.backend_options.noop = wgpu::NoopBackendOptions { enable: true, subgroup_min_size: Some(kind), ..Default::default() };
        pollster::block_on(wgpu::Instance::new(about).request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap()
    }

    /// It is only told when nothing waits in its queue, which has to be there still, as a window has it.
    fn lose((device, _queue): &(wgpu::Device, wgpu::Queue)) {
        device.destroy();
        assert!(device.poll(wgpu::PollType::Poll).unwrap().is_queue_empty());
    }

    #[test]
    fn a_device_that_is_lost_takes_no_newer_one_with_it() {
        static ONE: Mutex<Option<Open>> = Mutex::new(None);
        // Counted, as devices of two instances can't be told apart by comparing them.
        let opened = std::cell::Cell::new(0);
        let get = |card: &wgpu::Adapter| {
            let new = |_| {
                opened.set(opened.get() + 1);
                Ok(pollster::block_on(card.request_device(&wgpu::DeviceDescriptor::default())).unwrap())
            };
            device_of(&ONE, card, new).unwrap()
        };
        let (first, second) = (card(4), card(8));
        let old = get(&first);
        get(&first);
        assert_eq!(opened.get(), 1, "all windows on a card share one");
        let new = get(&second);
        assert_eq!(opened.get(), 2, "another card needs its own");
        lose(&old);
        get(&second);
        assert_eq!(opened.get(), 2, "the newer one still works");
        lose(&new);
        get(&second);
        assert_eq!(opened.get(), 3, "one that was lost isn't given again");
        get(&second);
        assert_eq!(opened.get(), 3);
    }
}
