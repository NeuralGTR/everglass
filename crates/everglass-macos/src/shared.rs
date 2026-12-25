//! Pictures in memory that programs and the graphics card share: IOSurface, sent from one program to another through a mach
//! port. What comes from the other program is checked here before anyone uses it.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::ptr::{NonNull, null_mut};
use std::time::{Duration, Instant};

use mach2::bootstrap::{bootstrap_check_in, bootstrap_look_up};
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_port::{mach_port_deallocate, mach_port_mod_refs};
use mach2::message::{
    MACH_MSG_PORT_DESCRIPTOR, MACH_MSG_SUCCESS, MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MOVE_SEND, MACH_MSGH_BITS, MACH_MSGH_BITS_COMPLEX,
    MACH_RCV_MSG, MACH_RCV_TIMED_OUT, MACH_RCV_TIMEOUT, MACH_RCV_TOO_LARGE, MACH_RCV_TRAILER_AUDIT, MACH_SEND_MSG, MACH_SEND_TIMEOUT,
    audit_token_t, mach_msg, mach_msg_audit_trailer_t, mach_msg_body_t, mach_msg_destroy, mach_msg_header_t, mach_msg_port_descriptor_t,
};
use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE, mach_port_t};
use mach2::traps::mach_task_self;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_metal::{MTLDevice, MTLPixelFormat, MTLTexture, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage};
use wgpu::hal::api::Metal;

/// Blue, green, red and alpha, a byte each.
const BGRA: u32 = super::code(*b"BGRA");
/// The widest and tallest that is taken.
const LARGEST: usize = 8192;
/// What a message of ours begins with, so that others are told apart.
const MARK: i32 = i32::from_be_bytes(*b"EGS1");

/// A picture in shared memory: blue, green, red and alpha, with the colours multiplied by alpha already.
pub struct Surface {
    raw: CFRetained<IOSurfaceRef>,
    width: u32,
    height: u32,
}

// SAFETY: Apple says that an IOSurface may be used from any thread and by several programs at once. It isn't changed through
// this type after it was made, and its reference count is atomic.
unsafe impl Send for Surface {}
// SAFETY: as above.
unsafe impl Sync for Surface {}

// SAFETY: both are as in Apple's IOSurfaceRef.h. The first gives a port that the caller owns, or 0. The second gives a surface
// that the caller owns, or null when the port isn't one of a surface, whatever else it is.
unsafe extern "C-unwind" {
    fn IOSurfaceCreateMachPort(surface: &IOSurfaceRef) -> mach_port_t;
    fn IOSurfaceLookupFromMachPort(port: mach_port_t) -> Option<NonNull<IOSurfaceRef>>;
}

#[link(name = "bsm")]
// SAFETY: as in <bsm/libbsm.h>. It only reads the numbers it is given.
unsafe extern "C" {
    safe fn audit_token_to_pid(token: audit_token_t) -> i32;
}

impl Surface {
    /// None unless it is a plain picture of a size and format that is known, whose rows lie in its memory.
    fn checked(raw: CFRetained<IOSurfaceRef>) -> Option<Self> {
        let (width, height, stride) = (raw.width(), raw.height(), raw.bytes_per_row());
        let sized = (1..=LARGEST).contains(&width) && (1..=LARGEST).contains(&height);
        let plain = raw.pixel_format() == BGRA && raw.plane_count() == 0;
        let fits = stride >= width.checked_mul(4)? && stride.checked_mul(height)? <= raw.alloc_size();
        (sized && plain && fits).then_some(Self { raw, width: width as u32, height: height as u32 })
    }

    /// A new one that is black and clear.
    fn empty(width: u32, height: u32) -> Option<Self> {
        if !(1..=LARGEST).contains(&(width as usize)) || !(1..=LARGEST).contains(&(height as usize)) {
            return None;
        }
        // SAFETY: these are constants of the system, there for as long as the program.
        let keys = unsafe { [kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat] };
        let values = [i64::from(width), i64::from(height), 4, i64::from(BGRA)].map(CFNumber::new_i64);
        let about = CFDictionary::<CFString, CFNumber>::from_slices(&keys, &values.each_ref().map(|v| &**v));
        // SAFETY: the keys are strings that IOSurface knows, and each has a number, as it wants.
        let raw = unsafe { IOSurfaceRef::new(about.as_opaque()) }?;
        Self::checked(raw)
    }

    /// One with these pixels, row after row without a gap. None when they don't fit or there is no memory.
    pub fn new(width: u32, height: u32, bgra: &[u8]) -> Option<Self> {
        let w = width as usize;
        if bgra.len() != w.checked_mul(height as usize)?.checked_mul(4)? {
            return None;
        }
        let new = Self::empty(width, height)?;
        let stride = new.raw.bytes_per_row();
        // SAFETY: no seed is asked for, which null says.
        if unsafe { new.raw.lock(IOSurfaceLockOptions::empty(), null_mut()) } != KERN_SUCCESS {
            return None;
        }
        let at: *mut u8 = new.raw.base_address().as_ptr().cast();
        for (k, row) in bgra.chunks_exact(w * 4).enumerate() {
            // SAFETY: `checked` made sure that `stride * height` bytes are there and a row isn't longer than `stride`. The
            // memory is locked, so it is there for the processor, and no one else knows of it yet.
            unsafe { at.add(k * stride).copy_from_nonoverlapping(row.as_ptr(), row.len()) };
        }
        // SAFETY: as above, and it was locked in the same way.
        unsafe { new.raw.unlock(IOSurfaceLockOptions::empty(), null_mut()) };
        Some(new)
    }

    /// Its width and height.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The same memory as a texture for this graphics card, without a copy. None when the card isn't one of Metal's or doesn't take it.
    pub fn texture(&self, device: &wgpu::Device) -> Option<wgpu::Texture> {
        let format = wgpu::TextureFormat::Bgra8Unorm;
        // SAFETY: the device is only asked for a new texture, and isn't destroyed.
        let metal = unsafe { device.as_hal::<Metal>() }?;
        let raw = self.on(metal.raw_device())?;
        let size = wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 };
        let copy = wgpu::hal::CopyExtent { width: self.width, height: self.height, depth: 1 };
        // SAFETY: the texture was made just now from this device, with this format, kind, size and one layer and level.
        let texture = unsafe { wgpu::hal::metal::Device::texture_from_raw(raw, format, MTLTextureType::Type2D, 1, 1, copy, None) };
        let about = wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        // SAFETY: it is from this device and as `about` says. Its memory holds pixels already, and Metal has no layouts that
        // the state could be wrong about.
        Some(unsafe { device.create_texture_from_hal::<Metal>(texture, &about, wgpu::TextureUses::RESOURCE) })
    }

    /// The same memory as a texture of Metal.
    fn on(&self, device: &ProtocolObject<dyn MTLDevice>) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
        // SAFETY: the size was checked and isn't zero, and the format is one that every card has.
        let about = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                self.width as usize,
                self.height as usize,
                false,
            )
        };
        about.setUsage(MTLTextureUsage::ShaderRead);
        // It has one plane, which is number 0, and its format has as many bytes for a pixel.
        device.newTextureWithDescriptor_iosurface_plane(&about, &self.raw, 0)
    }
}

/// One picture on its way: a port for its memory, and a number.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Message {
    head: mach_msg_header_t,
    body: mach_msg_body_t,
    port: mach_msg_port_descriptor_t,
    number: u64,
}

/// The same with what the system writes behind it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Received {
    message: Message,
    trailer: mach_msg_audit_trailer_t,
}

/// Where another program sends its pictures to.
pub struct Port {
    raw: mach_port_t,
    name: String,
}

/// A picture that came, with the number that the other program gave it.
pub struct Arrived {
    /// The picture. The other program has its memory too, and may write to it at any time.
    pub surface: Surface,
    /// Its number.
    pub number: u64,
}

fn millis(t: Duration) -> u32 {
    u32::try_from(t.as_millis()).unwrap_or(u32::MAX)
}

impl Port {
    /// A new one, with a name that no one can guess. An app in Apple's sandbox gets an error.
    pub fn open() -> Result<Self, String> {
        use std::io::Read;
        let mut chance = [0; 16];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut chance)).map_err(|e| e.to_string())?;
        let name = format!("everglass.{:032x}", u128::from_ne_bytes(chance));
        let c = CString::new(name.clone()).map_err(|e| e.to_string())?;
        let mut raw = MACH_PORT_NULL;
        // SAFETY: the name ends with a zero, and `raw` is there to be written. `bootstrap_port` is set before the program starts.
        let r = unsafe { bootstrap_check_in(mach2::bootstrap::bootstrap_port, c.as_ptr(), &raw mut raw) };
        if r == KERN_SUCCESS { Ok(Self { raw, name }) } else { Err(format!("The system gives no port: {r}")) }
    }

    /// What the other program needs to find it. It isn't a secret: whoever else sends something is found out.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Waits so long for a picture of the program with this number. Two pictures wait here at most. What others send, and what
    /// isn't a picture, is thrown away. The number has to be that of a program which this one started and hasn't waited for:
    /// only then no one else can have it.
    pub fn receive(&self, from: u32, wait: Duration) -> Result<Option<Arrived>, String> {
        let until = Instant::now() + wait;
        loop {
            let mut m = Received::default();
            let left = millis(until.saturating_duration_since(Instant::now()));
            let how = MACH_RCV_MSG | MACH_RCV_TIMEOUT | (MACH_RCV_TRAILER_AUDIT << 24) as i32;
            // SAFETY: there is room for as many bytes as are said, and any bytes are a valid `Received`. A longer message is
            // destroyed by the system. The port is ours.
            let r = unsafe { mach_msg((&raw mut m).cast(), how, 0, size_of::<Received>() as u32, self.raw, left, MACH_PORT_NULL) };
            match r {
                MACH_MSG_SUCCESS => {}
                MACH_RCV_TIMED_OUT => return Ok(None),
                MACH_RCV_TOO_LARGE if Instant::now() < until => continue,
                MACH_RCV_TOO_LARGE => return Ok(None),
                r => return Err(format!("The port is broken: {r:#x}")),
            }
            let surface = is_picture(&m, from).then(|| {
                // SAFETY: the system put this right to a port there. It gives a surface that is ours, or none.
                let raw = unsafe { IOSurfaceLookupFromMachPort(m.message.port.name) }?;
                // SAFETY: as above, it is ours to release.
                Surface::checked(unsafe { CFRetained::from_raw(raw) })
            });
            // SAFETY: the system wrote this message, so what it says is in it is there. This gives back every right that came
            // with it, also one that no one asked for. None is used after this.
            unsafe { mach_msg_destroy((&raw mut m).cast()) };
            if let Some(surface) = surface.flatten() {
                return Ok(Some(Arrived { surface, number: m.message.number }));
            }
            // However much of what isn't wanted comes, it ends in time.
            if Instant::now() >= until {
                return Ok(None);
            }
        }
    }
}

/// Whether it has the shape of ours and was sent by this program. The system wrote the sender, not the program.
fn is_picture(m: &Received, from: u32) -> bool {
    let (head, port, trailer) = (&m.message.head, &m.message.port, &m.trailer);
    // Only then what the system wrote is where we look for it.
    head.msgh_size as usize == size_of::<Message>()
        && trailer.msgh_trailer_type == 0
        && trailer.msgh_trailer_size as usize >= size_of::<mach_msg_audit_trailer_t>()
        && u32::try_from(audit_token_to_pid(trailer.msgh_audit)) == Ok(from)
        && head.msgh_id == MARK
        && head.msgh_bits & MACH_MSGH_BITS_COMPLEX != 0
        && m.message.body.msgh_descriptor_count == 1
        && u32::from(port.type_) == MACH_MSG_PORT_DESCRIPTOR
        && u32::from(port.disposition) == MACH_MSG_TYPE_MOVE_SEND
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: the right to receive is ours alone, and isn't used after this.
        unsafe { mach_port_mod_refs(mach_task_self(), self.raw, MACH_PORT_RIGHT_RECEIVE, -1) };
    }
}

/// The other end of a [`Port`], in the program that has the pictures.
pub struct Sender(mach_port_t);

impl Sender {
    /// Finds the port with this name.
    pub fn find(name: &str) -> Result<Self, String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let mut raw = MACH_PORT_NULL;
        // SAFETY: as in `Port::open`.
        let r = unsafe { bootstrap_look_up(mach2::bootstrap::bootstrap_port, name.as_ptr(), &raw mut raw) };
        if r == KERN_SUCCESS { Ok(Self(raw)) } else { Err(format!("There is no such port: {r}")) }
    }

    /// Sends a picture. When the other program doesn't take it in that time, or is gone, that is an error.
    pub fn send(&self, surface: &Surface, number: u64, wait: Duration) -> Result<(), String> {
        // SAFETY: the surface is alive. The port is ours and goes along with the message.
        let port = unsafe { IOSurfaceCreateMachPort(&surface.raw) };
        if port == MACH_PORT_NULL {
            return Err("The picture can't be sent.".into());
        }
        let size = size_of::<Message>() as u32;
        let mut m = Message {
            head: mach_msg_header_t {
                msgh_bits: MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0) | MACH_MSGH_BITS_COMPLEX,
                msgh_size: size,
                msgh_remote_port: self.0,
                msgh_id: MARK,
                ..mach_msg_header_t::default()
            },
            body: mach_msg_body_t { msgh_descriptor_count: 1 },
            port: mach_msg_port_descriptor_t::new(port, MACH_MSG_TYPE_MOVE_SEND),
            number,
        };
        // SAFETY: `m` is a whole message of this size, and says of itself what is in it.
        let r = unsafe {
            mach_msg((&raw mut m).cast(), MACH_SEND_MSG | MACH_SEND_TIMEOUT, size, 0, MACH_PORT_NULL, millis(wait), MACH_PORT_NULL)
        };
        if r == MACH_MSG_SUCCESS {
            return Ok(());
        }
        // SAFETY: it wasn't sent. Either it is as it was, or the system gave back what was in it, with one more right to the
        // other end. The message says which, and this returns all of it, so nothing is left behind.
        unsafe { mach_msg_destroy((&raw mut m).cast()) };
        Err(format!("The picture wasn't taken: {r:#x}"))
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        // SAFETY: this right to send is ours, and isn't used after this.
        unsafe { mach_port_deallocate(mach_task_self(), self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SAFETY: as in <mach/mach_port.h>.
    unsafe extern "C" {
        fn mach_port_get_refs(task: mach_port_t, name: mach_port_t, right: u32, refs: *mut u32) -> i32;
    }

    /// How many rights to send to the other end this program has.
    fn rights(to: &Sender) -> u32 {
        let mut n = 0;
        // SAFETY: the name is one of ours, and `n` is there to be written.
        let r = unsafe { mach_port_get_refs(mach_task_self(), to.0, mach2::port::MACH_PORT_RIGHT_SEND, &mut n) };
        assert_eq!(r, KERN_SUCCESS);
        n
    }

    #[test]
    fn a_picture_that_is_not_taken_leaves_nothing_behind() {
        let port = Port::open().unwrap();
        let to = Sender::find(port.name()).unwrap();
        let picture = Surface::new(1, 1, &[1, 2, 3, 4]).unwrap();
        let send = || to.send(&picture, 1, Duration::from_millis(1));
        while send().is_ok() {}
        let before = rights(&to);
        assert!((0..50).all(|_| send().is_err()));
        assert_eq!(rights(&to), before);
        assert!(port.receive(std::process::id(), Duration::from_secs(5)).unwrap().is_some());
        assert!(send().is_ok());
    }
}
