//! Which way to the graphics card the window takes.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use eframe::egui_wgpu::wgpu::{Backends, DeviceType, Instance};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};

/// Vulkan where a graphics card offers it, otherwise Direct3D 12, which every Windows 11 has, on the processor if need be.
/// Settling this first saves starting both: the window is up in half the time.
pub fn configuration() -> WgpuConfiguration {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    // WGPU_BACKEND in the environment has the last word.
    if Backends::from_env().is_none() {
        setup.instance_descriptor.backends = if has_vulkan_card() { Backends::VULKAN } else { Backends::PRIMARY };
    }
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..WgpuConfiguration::default() }
}

fn has_vulkan_card() -> bool {
    let mut descriptor = WgpuSetupCreateNew::without_display_handle().instance_descriptor;
    descriptor.backends = Backends::VULKAN;
    let instance = Instance::new(descriptor);
    // Outside a browser the list is there at once.
    match pin!(instance.enumerate_adapters(Backends::VULKAN)).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(cards) => cards.iter().any(|c| c.get_info().device_type != DeviceType::Cpu),
        Poll::Pending => false,
    }
}
