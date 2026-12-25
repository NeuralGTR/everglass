//! Pictures in memory that programs and the graphics card share: a dmabuf, opened with Vulkan. What comes from the other
//! program is checked here before anyone uses it. There is nothing else in this crate, and on other systems it is empty.
#![cfg(target_os = "linux")]
#![warn(missing_docs)]
#![allow(unsafe_code)]

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::os::fd::OwnedFd;

use ash::vk;
use wgpu::hal::api::Vulkan;

/// The widest and tallest that is taken.
const LARGEST: u32 = 8192;

/// How a picture lies in its memory. It has one plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// How many pixels wide it is.
    pub width: u32,
    /// How many pixels tall it is.
    pub height: u32,
    /// From the start of one row to the start of the next, in bytes.
    pub stride: u32,
    /// Where it begins, in bytes.
    pub offset: u32,
    /// How the graphics card orders the pixels, as Linux numbers it (`DRM_FORMAT_MOD_…`). 0 is row after row.
    pub modifier: u64,
    /// Whether blue comes first and then green and red, and not red, green and blue. Alpha is always last.
    pub blue_first: bool,
}

impl Layout {
    /// Whether it can be a picture that lies in so many bytes.
    fn check(&self, bytes: u64) -> Result<(), String> {
        let Self { width, height, stride, offset, .. } = *self;
        if !(1..=LARGEST).contains(&width) || !(1..=LARGEST).contains(&height) {
            return Err(format!("A picture can't be {width} by {height}: each side has 1 to {LARGEST} pixels."));
        }
        if stride < width * 4 || !stride.is_multiple_of(4) || !offset.is_multiple_of(4) {
            return Err(format!("Rows {stride} bytes apart that begin at {offset} don't fit {width} pixels."));
        }
        // None of these can run over: each has 32 bits.
        let end = u64::from(offset) + u64::from(stride) * u64::from(height - 1) + u64::from(width) * 4;
        if end > bytes { Err(format!("The picture needs {end} bytes, and its memory has {bytes}.")) } else { Ok(()) }
    }
}

const USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::SAMPLED;

/// Whether this card says that it takes such a picture, of this size, from other programs. Vulkan leaves it open what happens
/// when one that it doesn't take is opened anyway.
fn taken(device: &wgpu::hal::vulkan::Device, layout: &Layout) -> bool {
    let (vulkan, card) = (device.shared_instance().raw_instance(), device.raw_physical_device());
    let format = if layout.blue_first { vk::Format::B8G8R8A8_UNORM } else { vk::Format::R8G8B8A8_UNORM };
    let mut count = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut ask = vk::FormatProperties2::default().push_next(&mut count);
    // SAFETY: the card is one of this instance. Without a place for them, only the number of modifiers is written.
    unsafe { vulkan.get_physical_device_format_properties2(card, format, &mut ask) };
    let mut all = vec![vk::DrmFormatModifierPropertiesEXT::default(); count.drm_format_modifier_count as usize];
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default().drm_format_modifier_properties(&mut all);
    let mut ask = vk::FormatProperties2::default().push_next(&mut list);
    // SAFETY: as above, and the list says itself how many have room in it.
    unsafe { vulkan.get_physical_device_format_properties2(card, format, &mut ask) };
    let known = all.iter().any(|m| {
        m.drm_format_modifier == layout.modifier
            && m.drm_format_modifier_plane_count == 1
            && m.drm_format_modifier_tiling_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE)
    });
    if !known {
        return false;
    }
    let mut order = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
        .drm_format_modifier(layout.modifier)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let mut from = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
    let what = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(format)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(USAGE)
        .push_next(&mut order)
        .push_next(&mut from);
    let mut foreign = vk::ExternalImageFormatProperties::default();
    let mut most = vk::ImageFormatProperties2::default().push_next(&mut foreign);
    // SAFETY: the card is one of this instance and knows this modifier, as said above. All that is pointed to is alive.
    if unsafe { vulkan.get_physical_device_image_format_properties2(card, &what, &mut most) }.is_err() {
        return false;
    }
    let extent = most.image_format_properties.max_extent;
    extent.width >= layout.width
        && extent.height >= layout.height
        && foreign.external_memory_properties.external_memory_features.contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
}

/// This memory of another program as a texture for this graphics card, without a copy. An error when it isn't what `layout`
/// says, as far as anyone can tell, or when the card doesn't take it.
pub fn texture(device: &wgpu::Device, memory: OwnedFd, layout: Layout) -> Result<wgpu::Texture, String> {
    // The system says how large it is. What isn't a file, such as a pipe, has no end to go to.
    let mut memory = File::from(memory);
    let bytes = memory.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    layout.check(bytes)?;
    if !device.features().contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF) {
        return Err("The driver of the graphics card takes no memory of other programs.".into());
    }
    // SAFETY: the device is only asked for a new texture, and isn't destroyed.
    let vulkan = unsafe { device.as_hal::<Vulkan>() }.ok_or("The window isn't drawn with Vulkan.")?;
    if !taken(&vulkan, &layout) {
        return Err(format!("The graphics card takes no picture that is ordered like this: {:#x}.", layout.modifier));
    }
    let size = wgpu::Extent3d { width: layout.width, height: layout.height, depth_or_array_layers: 1 };
    let format = if layout.blue_first { wgpu::TextureFormat::Bgra8Unorm } else { wgpu::TextureFormat::Rgba8Unorm };
    let about = wgpu::hal::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUses::RESOURCE,
        memory_flags: wgpu::hal::MemoryFlags::empty(),
        view_formats: Vec::new(),
    };
    // SAFETY: the feature is there, and the card said that it takes this format, order and size. The layout lies inside of the
    // memory. The driver finds out itself whether it is a dmabuf, and closes it in any case.
    let raw = unsafe { vulkan.texture_from_dmabuf_fd(memory.into(), &about, layout.modifier, layout.stride.into(), layout.offset.into()) }
        .map_err(|e| e.to_string())?;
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
    // SAFETY: it was made from this device just now, as `about` says. Its pixels are there already and may not be thrown away,
    // which is what any other state would allow. The order of the pixels is given by the modifier, not by the state.
    Ok(unsafe { device.create_texture_from_hal::<Vulkan>(raw, &about, wgpu::TextureUses::RESOURCE) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_lies_inside_of_its_memory() {
        let good = Layout { width: 10, height: 3, stride: 64, offset: 32, modifier: 0, blue_first: true };
        let needs = 32 + 64 * 2 + 40;
        assert!(good.check(needs).is_ok());
        assert!(good.check(needs - 1).is_err());
        let most = u64::MAX;
        for bad in [
            Layout { width: 0, ..good },
            Layout { height: 0, ..good },
            Layout { width: LARGEST + 1, stride: u32::MAX - 3, ..good },
            Layout { height: u32::MAX, ..good },
            Layout { stride: 36, ..good },
            Layout { stride: 66, ..good },
            Layout { offset: 1, ..good },
        ] {
            assert!(bad.check(most).is_err(), "{bad:?}");
        }
        let far = Layout { stride: u32::MAX - 3, offset: u32::MAX - 3, height: LARGEST, ..good };
        assert!(far.check(1 << 40).is_ok() && far.check(1 << 30).is_err());
    }
}
