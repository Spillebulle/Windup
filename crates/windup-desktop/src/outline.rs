//! The outline round the recorded area on the viewport host (Windows and
//! X11): one small click-through window per strip
//! (`windup_core::video::outline`), outside the area, so it is never in the
//! recording. Plain windows of the platform's own rather than viewports: they
//! are drawn once and cost a running recording nothing.

use windup_core::capture::DRect;
use windup_core::video::outline::{Measures, strips};

/// The outline while it is on the screen; dropping it takes it down.
pub(crate) struct Outline {
    _windows: platform::Windows,
}

impl Outline {
    /// Round `area`, all in desktop units; `scale` is how many of them one
    /// screen point is there. The colours are RGB. `None` where no side has
    /// room, or the windows cannot be made.
    pub(crate) fn open(
        area: DRect,
        monitors: &[DRect],
        scale: f32,
        accent: [u8; 3],
        under: [u8; 3],
    ) -> Option<Self> {
        let m = Measures::at(scale);
        let strips = strips(area, monitors, m);
        if strips.is_empty() {
            log::info!("recording: no room for the outline");
            return None;
        }
        match platform::Windows::open(&strips, m.dash, accent, under) {
            Ok(windows) => {
                log::info!("recording: outline of {} strips", strips.len());
                Some(Self { _windows: windows })
            }
            Err(e) => {
                log::warn!("recording: no outline: {e}");
                None
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, ULW_ALPHA,
        UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windup_core::capture::DRect;
    use windup_core::video::outline::pixels;

    pub(super) struct Windows(Vec<HWND>);

    impl Windows {
        pub(super) fn open(
            strips: &[DRect],
            dash: u32,
            accent: [u8; 3],
            under: [u8; 3],
        ) -> Result<Self, String> {
            // What was made so far is dropped, and so closed, on an error.
            let mut made = Windows(Vec::new());
            for strip in strips {
                made.add(*strip, &pixels(*strip, dash, accent, under))?;
            }
            Ok(made)
        }

        fn add(&mut self, strip: DRect, bgra: &[u8]) -> Result<(), String> {
            let failed = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
            let (w, h) = (strip.w as i32, strip.h as i32);
            // A system class: the picture is the window's own, so there is
            // nothing to paint and no message to answer.
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: `class` is NUL-terminated and outlives the call.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP,
                    strip.x as i32,
                    strip.y as i32,
                    w,
                    h,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                return Err(failed("window"));
            }
            self.0.push(hwnd);
            // SAFETY: every handle made here is released here; the bitmap
            // holds `w * h` four-byte pixels, the length of `bgra`.
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                if dc.is_null() {
                    return Err(failed("device context"));
                }
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // Top row first.
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    dc,
                    &info,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if bitmap.is_null() || bits.is_null() {
                    let e = failed("bitmap");
                    DeleteDC(dc);
                    return Err(e);
                }
                debug_assert_eq!(bgra.len(), (w * h * 4) as usize);
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
                let old = SelectObject(dc, bitmap);
                let at = POINT {
                    x: strip.x as i32,
                    y: strip.y as i32,
                };
                let size = SIZE { cx: w, cy: h };
                let from = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let ok = UpdateLayeredWindow(
                    hwnd,
                    std::ptr::null_mut(),
                    &at,
                    &size,
                    dc,
                    &from,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                let drawn = if ok == 0 {
                    Err(failed("picture"))
                } else {
                    Ok(())
                };
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteDC(dc);
                drawn?;
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            Ok(())
        }
    }

    impl Drop for Windows {
        fn drop(&mut self) {
            for hwnd in self.0.drain(..) {
                // SAFETY: made by `add`, on this same (the UI) thread.
                unsafe { DestroyWindow(hwnd) };
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowRect, IsWindow, IsWindowVisible,
        };

        /// Real windows, off every monitor.
        #[test]
        fn the_strips_are_shown_where_asked_and_gone_when_dropped() {
            let strip = DRect {
                x: -30000.0,
                y: -30000.0,
                w: 40.0,
                h: 2.0,
            };
            // SAFETY: plain queries on windows of this test's own.
            unsafe {
                let Ok(w) = Windows::open(&[strip], 4, [200, 100, 0], [0; 3]) else {
                    eprintln!("skipped: no desktop to make a window on");
                    return;
                };
                let hwnd = w.0[0];
                let mut r: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut r);
                assert_eq!(
                    (r.left, r.top, r.right, r.bottom),
                    (-30000, -30000, -29960, -29998)
                );
                assert_ne!(IsWindowVisible(hwnd), 0);
                assert_ne!(GetForegroundWindow(), hwnd, "it never takes the focus");
                drop(w);
                assert_eq!(IsWindow(hwnd), 0);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use windup_core::capture::DRect;
    use windup_core::video::outline::pixels;
    use x11rb::connection::Connection;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::{
        ClipOrdering, ConnectionExt as _, CreateGCAux, CreateWindowAux, ImageFormat, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;

    /// The windows go with the connection that made them.
    pub(super) struct Windows {
        _conn: RustConnection,
    }

    impl Windows {
        pub(super) fn open(
            strips: &[DRect],
            dash: u32,
            accent: [u8; 3],
            under: [u8; 3],
        ) -> Result<Self, String> {
            let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
            let screen = conn.setup().roots.get(screen).ok_or("no X screen")?;
            let (root, depth) = (screen.root, screen.root_depth);
            if depth != 24 {
                return Err(format!("a screen of depth {depth}"));
            }
            let draw = || -> Result<(), Box<dyn std::error::Error>> {
                for strip in strips {
                    let (x, y) = (strip.x as i16, strip.y as i16);
                    let (w, h) = (strip.w as u16, strip.h as u16);
                    let bgrx = pixels(*strip, dash, accent, under);
                    // As the window's background, so the server repaints it
                    // whenever something moves off it.
                    let picture = conn.generate_id()?;
                    conn.create_pixmap(depth, picture, root, w, h)?;
                    let gc = conn.generate_id()?;
                    conn.create_gc(gc, picture, &CreateGCAux::new())?;
                    conn.put_image(
                        ImageFormat::Z_PIXMAP,
                        picture,
                        gc,
                        w,
                        h,
                        0,
                        0,
                        0,
                        depth,
                        &bgrx,
                    )?;
                    let win = conn.generate_id()?;
                    // Past the window manager: no frame, no focus.
                    conn.create_window(
                        depth,
                        win,
                        root,
                        x,
                        y,
                        w,
                        h,
                        0,
                        WindowClass::INPUT_OUTPUT,
                        0,
                        &CreateWindowAux::new()
                            .override_redirect(1)
                            .background_pixmap(picture),
                    )?;
                    // No part of it takes the pointer. Checked: one that did
                    // would swallow clicks, so it is not shown.
                    conn.shape_rectangles(
                        SO::SET,
                        SK::INPUT,
                        ClipOrdering::UNSORTED,
                        win,
                        0,
                        0,
                        &[],
                    )?
                    .check()?;
                    conn.map_window(win)?.check()?;
                    conn.free_gc(gc)?;
                    conn.free_pixmap(picture)?;
                }
                conn.flush()?;
                Ok(())
            };
            draw().map_err(|e| e.to_string())?;
            Ok(Self { _conn: conn })
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod platform {
    use windup_core::capture::DRect;

    pub(super) struct Windows;

    impl Windows {
        pub(super) fn open(_: &[DRect], _: u32, _: [u8; 3], _: [u8; 3]) -> Result<Self, String> {
            Err("not on this platform".into())
        }
    }
}
