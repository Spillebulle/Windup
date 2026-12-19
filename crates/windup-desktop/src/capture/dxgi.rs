//! Desktop Duplication: a monitor's composed picture, copied on the GPU.
//!
//! GDI's `BitBlt` from the screen took 70 to 130 ms for three 2560 x 1440
//! monitors (each on its own thread), and every capture, Steps picture and
//! colour pick waited for it. A duplicated frame is the same picture, pixel
//! for pixel, in 3 to 8 ms a monitor (measured December 2026, RTX 3080).
//!
//! Making the D3D11 device takes 300 to 500 ms, so it is made ahead of time,
//! on a thread of its own ([`warm`]), and kept: about 10 MB of VRAM. Until it
//! is there, or whenever anything here fails (a rotated or HDR monitor, a
//! monitor on another adapter, the secure desktop, another program holding
//! every duplication), the caller takes the monitor with GDI as before.
//!
//! The first frame a new duplication hands over is empty (black, no present
//! time); the picture comes with the next one, which the compositor sends at
//! once even when nothing on the screen changes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ::windows::Win32::Foundation::HMODULE;
use ::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use ::windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use ::windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
};
use ::windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIFactory1, IDXGIOutput1, IDXGIOutput6,
    IDXGIResource,
};
use ::windows::core::Interface;
use image::RgbaImage;

/// How long a monitor's picture may take before GDI is asked instead.
const BUDGET: Duration = Duration::from_millis(250);

/// One adapter's device.
struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

/// A monitor's output, by the GDI device name (`\\.\DISPLAY1`).
struct Output {
    name: String,
    output: IDXGIOutput1,
    gpu: usize,
}

struct Duplicator {
    factory: IDXGIFactory1,
    gpus: Vec<Gpu>,
    outputs: Vec<Output>,
}

// SAFETY: D3D11 devices and DXGI factories and outputs are free-threaded.
// The immediate context is not, so `make` turns on its own lock
// (`SetMultithreadProtected`) before it is ever shared.
unsafe impl Send for Duplicator {}
unsafe impl Sync for Duplicator {}

static READY: Mutex<Option<Arc<Duplicator>>> = Mutex::new(None);
static WARMING: AtomicBool = AtomicBool::new(false);

/// Makes the device on a thread of its own, unless it is there or being
/// made. Cheap to call every frame.
pub(crate) fn warm() {
    if READY.lock().is_ok_and(|r| r.is_some()) || WARMING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("windup-dxgi".into())
        .spawn(|| {
            let started = Instant::now();
            match make() {
                Ok(d) => {
                    log::debug!(
                        "capture: duplication ready in {} ms, {} outputs",
                        started.elapsed().as_millis(),
                        d.outputs.len()
                    );
                    if let Ok(mut r) = READY.lock() {
                        *r = Some(Arc::new(d));
                    }
                }
                Err(e) => log::warn!("capture: no desktop duplication, GDI it is: {e}"),
            }
            WARMING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        WARMING.store(false, Ordering::Release);
    }
}

/// [`warm`], then waits up to two seconds for it: for the test commands,
/// which take one picture and end.
pub(crate) fn warm_and_wait() {
    warm();
    let until = Instant::now() + Duration::from_secs(2);
    while WARMING.load(Ordering::Acquire) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Lets the device go: nothing that would use it is on.
pub(crate) fn release() {
    if let Ok(mut r) = READY.lock() {
        *r = None;
    }
}

/// Forgets the device and makes a new one: the adapters or monitors changed,
/// or the driver was reset.
fn renew() {
    release();
    warm();
}

fn make() -> Result<Duplicator, String> {
    let fail = |what: &str, e: ::windows::core::Error| format!("{what}: {e}");
    // SAFETY: plain DXGI and D3D11 calls; every object is owned by the
    // returned value or dropped here.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| fail("factory", e))?;
        let mut gpus = Vec::new();
        let mut outputs = Vec::new();
        let mut a = 0;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            a += 1;
            let mut found = Vec::new();
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                o += 1;
                let Ok(output) = output.cast::<IDXGIOutput1>() else {
                    continue;
                };
                let Ok(desc) = output.GetDesc() else {
                    continue;
                };
                found.push((wide(&desc.DeviceName), output));
            }
            // An adapter with no monitor (a second GPU, WARP) gets no device.
            if found.is_empty() {
                continue;
            }
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| fail("device", e))?;
            let (Some(device), Some(context)) = (device, context) else {
                return Err("the device came back empty".into());
            };
            // Returns the setting it had, which does not matter.
            let _ = context
                .cast::<ID3D11Multithread>()
                .map_err(|e| fail("multithread", e))?
                .SetMultithreadProtected(true);
            let gpu = gpus.len();
            gpus.push(Gpu { device, context });
            outputs.extend(
                found
                    .into_iter()
                    .map(|(name, output)| Output { name, output, gpu }),
            );
        }
        if outputs.is_empty() {
            return Err("no adapter has a monitor".into());
        }
        Ok(Duplicator {
            factory,
            gpus,
            outputs,
        })
    }
}

fn wide(name: &[u16]) -> String {
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..len])
}

/// The monitor `name` (GDI's device name), `w` x `h` physical pixels, as
/// RGBA. An error means: ask GDI. Call with the thread per-monitor DPI
/// aware, as GDI's own copy is.
pub(crate) fn shoot(name: &str, w: u32, h: u32) -> Result<RgbaImage, String> {
    let Some(d) = READY.lock().ok().and_then(|r| r.clone()) else {
        warm();
        return Err("not ready yet".into());
    };
    // SAFETY: plain DXGI call on a live factory.
    if !unsafe { d.factory.IsCurrent() }.as_bool() {
        renew();
        return Err("the adapters changed".into());
    }
    let Some(out) = d.outputs.iter().find(|o| o.name == name) else {
        renew();
        return Err(format!("no output named {name}"));
    };
    let gpu = &d.gpus[out.gpu];
    // SAFETY: as in `copy`.
    let result = unsafe { copy(gpu, &out.output, w, h) };
    if let Err(e) = &result
        && (e.code() == DXGI_ERROR_DEVICE_REMOVED || e.code() == DXGI_ERROR_DEVICE_RESET)
    {
        renew();
    }
    result.map_err(|e| e.message())?
}

/// Duplicates `output`, waits for its first real frame and reads it back.
///
/// # Safety
/// `gpu` must be the device of `output`'s adapter, with its context
/// protected for use from several threads (as `make` leaves it).
unsafe fn copy(
    gpu: &Gpu,
    output: &IDXGIOutput1,
    w: u32,
    h: u32,
) -> ::windows::core::Result<Result<RgbaImage, String>> {
    unsafe {
        let desc = output.GetDesc()?;
        if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
            && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED
        {
            return Ok(Err("a rotated monitor".into()));
        }
        // An HDR monitor's frames are not the 8-bit picture GDI gives.
        if let Ok(o6) = output.cast::<IDXGIOutput6>()
            && o6
                .GetDesc1()
                .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
        {
            return Ok(Err("an HDR monitor".into()));
        }

        let dup = output.DuplicateOutput(&gpu.device)?;
        let deadline = Instant::now() + BUDGET;
        let frame: IDXGIResource = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Err("no frame in time".into()));
            }
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match dup.AcquireNextFrame(left.as_millis() as u32, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    return Ok(Err("no frame in time".into()));
                }
                Err(e) => return Err(e),
            }
            // A frame with no present time carries no picture (the first
            // one, or only the pointer moved).
            match res {
                Some(res) if info.LastPresentTime != 0 => break res,
                _ => dup.ReleaseFrame()?,
            }
        };
        let texture: ID3D11Texture2D = frame.cast()?;
        let mut td = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut td);
        if td.Format != DXGI_FORMAT_B8G8R8A8_UNORM || (td.Width, td.Height) != (w, h) {
            dup.ReleaseFrame()?;
            return Ok(Err(format!(
                "a {}x{} frame in format {:?} for a {w}x{h} monitor",
                td.Width, td.Height, td.Format
            )));
        }
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..td
        };
        let mut staging = None;
        gpu.device
            .CreateTexture2D(&staging_desc, None, Some(&mut staging))?;
        let Some(staging) = staging else {
            dup.ReleaseFrame()?;
            return Ok(Err("no staging texture".into()));
        };
        gpu.context.CopyResource(&staging, &texture);
        drop(texture);
        drop(frame);
        dup.ReleaseFrame()?;

        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let stride = map.RowPitch as usize;
        // The last row need not be padded out to the pitch.
        let len = stride * (h as usize - 1) + w as usize * 4;
        let image = super::bgra_to_rgba(
            std::slice::from_raw_parts(map.pData as *const u8, len),
            w,
            h,
            stride,
        );
        gpu.context.Unmap(&staging, 0);
        // D3D11 frees a released texture only when its context is flushed:
        // without this the last three pictures (45 MB) stayed in VRAM.
        drop(staging);
        gpu.context.Flush();
        Ok(Ok(image))
    }
}
