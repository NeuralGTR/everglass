//! Pictures in memory that programs and the graphics card share: textures of Direct3D, by their handle. What comes from the
//! other program is checked here before anyone uses it.
#![allow(unsafe_code)]

use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;

use wgpu::hal::api::Dx12;
use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, GENERIC_ALL, HANDLE};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_FLAG_SHARED, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS, D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE,
    D3D12_RESOURCE_STATE_COMMON, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::PCWSTR;

/// The widest and tallest that is taken.
const LARGEST: u32 = 8192;

fn said<T>(r: windows::core::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

/// The handles of a program that this one started.
pub struct Handles(OwnedHandle);

impl Handles {
    /// Those of this program.
    pub fn of(child: &Child) -> Result<Self, String> {
        child.as_handle().try_clone_to_owned().map(Self).map_err(|e| e.to_string())
    }

    /// The texture that has this handle in the other program, on this graphics card. An error when it is anything else, or on
    /// another card. The handle stays the other program's to close.
    pub fn texture(&self, handle: u64, device: &wgpu::Device) -> Result<wgpu::Texture, String> {
        // The negative ones aren't handles but stand for programs and threads.
        let theirs = isize::try_from(handle).ok().filter(|h| *h > 0).ok_or("This isn't a handle.")?;
        let mut raw = HANDLE::default();
        // SAFETY: the first handle is of a program and ours, and the system knows whether that program has the second one. The
        // new one is for this program alone.
        said(unsafe {
            DuplicateHandle(
                HANDLE(self.0.as_raw_handle()),
                HANDLE(theirs as _),
                GetCurrentProcess(),
                &mut raw,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        })?;
        // SAFETY: it was made just now and is ours to close. That closes no one else's.
        let ours = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        // SAFETY: the device is only asked for a resource, and isn't destroyed.
        let d3d = unsafe { device.as_hal::<Dx12>() }.ok_or("The window isn't drawn with Direct3D 12.")?;
        let mut resource: Option<ID3D12Resource> = None;
        // SAFETY: the handle is open. Direct3D finds out itself what it is, and gives a resource or an error.
        said(unsafe { d3d.raw_device().OpenSharedHandle(HANDLE(ours.as_raw_handle()), &mut resource) })?;
        let resource = resource.ok_or("The handle isn't one of a picture.")?;
        // SAFETY: it only reads what the resource is.
        let about = unsafe { resource.GetDesc() };
        let (width, height, format) = checked(&about)?;
        // SAFETY: `checked` made sure of the format, the size, and one layer, level and sample.
        Ok(unsafe { as_ours(device, resource, format, width, height, wgpu::TextureUsages::TEXTURE_BINDING) })
    }
}

/// Its size and format, when it is a plain picture that can be shown.
fn checked(about: &D3D12_RESOURCE_DESC) -> Result<(u32, u32, wgpu::TextureFormat), String> {
    let (width, height) = (u32::try_from(about.Width).unwrap_or(u32::MAX), about.Height);
    if !(1..=LARGEST).contains(&width) || !(1..=LARGEST).contains(&height) {
        return Err(format!("A picture can't be {width} by {height}: each side has 1 to {LARGEST} pixels."));
    }
    let plain = about.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && (about.DepthOrArraySize, about.MipLevels, about.SampleDesc.Count) == (1, 1, 1)
        && !about.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE);
    match about.Format {
        DXGI_FORMAT_B8G8R8A8_UNORM if plain => Ok((width, height, wgpu::TextureFormat::Bgra8Unorm)),
        DXGI_FORMAT_R8G8B8A8_UNORM if plain => Ok((width, height, wgpu::TextureFormat::Rgba8Unorm)),
        f => Err(format!("The picture is of a kind that isn't known, in format {}.", f.0)),
    }
}

/// # Safety
///
/// The resource has to be from this device, a plain picture with one layer, level and sample, and of this format and size.
unsafe fn as_ours(
    device: &wgpu::Device,
    resource: ID3D12Resource,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    // SAFETY: the caller made sure of it.
    let raw = unsafe { wgpu::hal::dx12::Device::texture_from_raw(resource, format, wgpu::TextureDimension::D2, size, 1, 1) };
    let about = wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    };
    // SAFETY: as above. Memory that is shared is in the common state between the programs that use it, which is what
    // `UNINITIALIZED` says for Direct3D. It doesn't throw away what is in it.
    unsafe { device.create_texture_from_hal::<Dx12>(raw, &about, wgpu::TextureUses::UNINITIALIZED) }
}

/// A new texture that other programs can open, and its handle: the other end of [`Handles`].
pub fn shared_texture(device: &wgpu::Device, width: u32, height: u32) -> Result<(wgpu::Texture, OwnedHandle), String> {
    // SAFETY: the device is only asked for a resource, and isn't destroyed.
    let d3d = unsafe { device.as_hal::<Dx12>() }.ok_or("This isn't Direct3D 12.")?;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let about = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
        ..Default::default()
    };
    let (width, height, format) = checked(&about)?;
    let mut resource: Option<ID3D12Resource> = None;
    // SAFETY: both descriptions live until it returns, and Direct3D checks them.
    said(unsafe {
        d3d.raw_device().CreateCommittedResource(&heap, D3D12_HEAP_FLAG_SHARED, &about, D3D12_RESOURCE_STATE_COMMON, None, &mut resource)
    })?;
    let resource = resource.ok_or("There is no memory for a picture.")?;
    // SAFETY: the resource was made to be shared. The new handle has no name and is ours to close.
    let handle = unsafe {
        let raw = said(d3d.raw_device().CreateSharedHandle(&resource, None, GENERIC_ALL.0, PCWSTR::null()))?;
        OwnedHandle::from_raw_handle(raw.0)
    };
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    // SAFETY: it was made from this device just now, as `about` says.
    Ok((unsafe { as_ours(device, resource, format, width, height, usage) }, handle))
}
