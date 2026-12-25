//! Without shared memory, every picture comes as pixels, and each window has the graphics card for itself.

use std::sync::Arc;

use everglass_core::Shared;

use crate::Error;

type Opened = Result<(wgpu::Device, wgpu::Queue), Error>;

pub(crate) fn instance() -> wgpu::Instance {
    wgpu::Instance::default()
}

pub(crate) fn device(_: &wgpu::Adapter, open: impl FnOnce(wgpu::Features) -> Opened) -> Opened {
    open(wgpu::Features::empty())
}

pub(crate) fn texture(_: &wgpu::Device, _: &Arc<dyn Shared>) -> Option<wgpu::Texture> {
    None
}
