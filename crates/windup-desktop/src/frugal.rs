//! Asks the graphics driver for as little video memory as Windup needs.
//!
//! wgpu's default (`MemoryHints::Performance`) reserves memory in blocks of
//! 256 MB, and a block is taken whole as soon as the first texture lands in
//! it. Windup draws a few small windows and, now and then, one picture per
//! monitor, so that block was mostly empty: about 300 MB of VRAM for a
//! program sitting in the tray (measured on Windows 11, DX12, an RTX 3080,
//! December 2026: 301 MB with one small window, 53 MB with `MemoryUsage`).
//! With small blocks a monitor-sized picture gets an allocation of its own,
//! which is handed back when the capture closes.

/// The hint every device Windup makes is created with.
pub(crate) const HINTS: wgpu::MemoryHints = wgpu::MemoryHints::MemoryUsage;

/// Makes eframe's device with [`HINTS`], keeping everything else it asks for.
pub(crate) fn options(options: &mut eframe::NativeOptions) {
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        let base = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor {
            memory_hints: HINTS,
            ..base(adapter)
        });
    }
}
