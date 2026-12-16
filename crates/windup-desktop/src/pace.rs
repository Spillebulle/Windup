//! One wait per frame on Windows, instead of one per window.
//!
//! `update` paints every window Windup has open on one thread: the settings
//! window (cloaked in the tray or not) and a capture overlay per monitor.
//! Presented with vsync, each has a queue of finished frames of its own, and
//! whichever is full blocks them all. With three monitors that was 20 to
//! 35 ms at a time, and the picture shown was the oldest in its queue: the
//! loupe trailed far behind the pointer. So Windows presents without waiting
//! (see [`options`]), the desktop compositor keeps the picture whole, and
//! [`Pacer`] holds the loop to the fastest monitor's rate, or anything that
//! asks for the next frame at once would spin.

use std::time::{Duration, Instant};

/// The rate when no monitor says its own.
const FALLBACK_HZ: u32 = 60;
/// How long a monitor's rate is taken as still true.
const ASK_AGAIN: Duration = Duration::from_secs(5);

/// Presents without waiting for the monitor. Not Mailbox by name: a driver
/// without it would refuse the surface, and `AutoNoVsync` falls back.
pub(crate) fn options(options: &mut eframe::NativeOptions) {
    options.wgpu_options.present_mode = wgpu::PresentMode::AutoNoVsync;
    dx12_only(options);
}

/// DirectX 12 only, unless `WGPU_BACKEND` says otherwise. Windows always
/// has it (WARP without a GPU). The default list adds Vulkan and OpenGL,
/// and on NVIDIA both are `nvoglv64.dll`, which left a thread that later
/// called into a DLL already unloaded: Windup crashed while an elevated
/// window had the keyboard, once the helper made that something it handles.
pub(crate) fn dx12_only(options: &mut eframe::NativeOptions) {
    if wgpu::Backends::from_env().is_none()
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
    }
}

/// Puts Windup one step ahead of ordinary programs. It does next to nothing
/// until a shortcut is pressed, and then has to answer though a build or a
/// render is using every core: at the same priority it waits its turn behind
/// them, for seconds. The programs it starts (FFmpeg) get the normal one.
pub(crate) fn ahead_of_the_rest() {
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
    };
    // SAFETY: plain call on this process.
    if unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) } == 0 {
        log::warn!("could not raise Windup's priority");
    }
}

/// What is left of a frame at `hz`, `spent` after the last one ended.
fn left(spent: Duration, hz: u32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(hz.max(1))).saturating_sub(spent)
}

#[derive(Default)]
pub(crate) struct Pacer {
    last: Option<Instant>,
    rate: Option<(u32, Instant)>,
}

impl Pacer {
    /// The end of `update`, after the overlays are painted: sleeps what is
    /// left of the frame. Never after an idle spell, so the first frame
    /// following one is not held back.
    pub(crate) fn frame_done(&mut self) {
        let hz = match self.rate {
            Some((hz, asked)) if asked.elapsed() < ASK_AGAIN => hz,
            _ => {
                let hz = crate::capture::windows::monitor_list()
                    .into_iter()
                    .filter_map(|(_, hz)| hz)
                    .max()
                    .unwrap_or(FALLBACK_HZ);
                self.rate = Some((hz, Instant::now()));
                hz
            }
        };
        if let Some(last) = self.last {
            let wait = left(last.elapsed(), hz);
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        self.last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_frame_waits_out_the_rest_of_its_time() {
        assert_eq!(
            left(Duration::from_millis(4), 100),
            Duration::from_millis(6)
        );
    }

    #[test]
    fn a_slow_frame_or_an_idle_spell_does_not_wait() {
        assert_eq!(left(Duration::from_millis(10), 100), Duration::ZERO);
        assert_eq!(left(Duration::from_secs(3), 240), Duration::ZERO);
    }

    #[test]
    fn frames_asked_for_at_once_are_held_to_the_rate() {
        let mut p = Pacer {
            last: None,
            rate: Some((100, Instant::now())),
        };
        let start = Instant::now();
        for _ in 0..11 {
            p.frame_done();
        }
        // Ten waits: the first frame has nothing to wait for.
        assert!(start.elapsed() >= Duration::from_millis(100));
    }
}
