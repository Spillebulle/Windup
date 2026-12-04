//! The outline round the recorded area on the layer host: one layer surface
//! per strip (`windup_core::video::outline`), outside the area. Drawn once
//! into shared memory, so it costs a running recording nothing, and with an
//! empty input region, so every click goes to what is under it.

use super::{State, screencopy};
use smithay_client_toolkit::compositor::Region;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerSurface,
};
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use wayland_client::protocol::wl_shm;
use windup_core::capture::DRect;
use windup_core::video::outline::{Measures, pixels, strips};

/// The colours, as RGB: the dashes and what is between them.
pub struct OutlineSetup {
    /// The recorded area, in the desktop's logical layout.
    pub rect: DRect,
    pub accent: [u8; 3],
    pub under: [u8; 3],
}

pub(super) struct Strip {
    layer: LayerSurface,
    rect: DRect,
    pixels: Vec<u8>,
    /// Kept while the compositor may read it.
    buffer: Option<(SlotPool, Buffer)>,
}

impl State {
    pub(super) fn open_outline(&mut self, setup: OutlineSetup) {
        self.close_outline();
        let Some(shell) = &self.layer_shell else {
            return;
        };
        let region = match Region::new(&self.compositor) {
            Ok(region) => region,
            Err(e) => {
                // Without it the strips would take clicks.
                log::warn!("recording: no outline: {e}");
                return;
            }
        };
        // Wayland lays monitors out in points, whatever their scale.
        let m = Measures::at(1.0);
        let outputs = screencopy::outputs_of(&self.output_state);
        let layouts: Vec<DRect> = outputs.iter().map(|o| o.layout).collect();
        for rect in strips(setup.rect, &layouts, m) {
            let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let Some(o) = outputs.iter().find(|o| o.layout.contains(cx, cy)) else {
                continue;
            };
            let surface = self.compositor.create_surface(&self.qh);
            surface.set_input_region(Some(region.wl_region()));
            let layer = shell.create_layer_surface(
                &self.qh,
                surface,
                Layer::Overlay,
                Some("windup-outline"),
                Some(&o.output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            // Margins from the output's edge, not a panel's.
            layer.set_exclusive_zone(-1);
            layer.set_margin(
                (rect.y - o.layout.y) as i32,
                0,
                0,
                (rect.x - o.layout.x) as i32,
            );
            layer.set_size(rect.w as u32, rect.h as u32);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            // With no buffer: asks for the configure.
            layer.commit();
            self.outline.push(Strip {
                layer,
                pixels: pixels(rect, m.dash, setup.accent, setup.under),
                rect,
                buffer: None,
            });
        }
        log::info!("recording: outline of {} strips", self.outline.len());
        let _ = self.conn.flush();
    }

    pub(super) fn close_outline(&mut self) {
        if !self.outline.is_empty() {
            self.outline.clear();
            log::info!("recording: outline closed");
            let _ = self.conn.flush();
        }
    }

    /// Draws the strip `layer` is, once it may be. False when it is none.
    pub(super) fn outline_configured(&mut self, layer: &LayerSurface) -> bool {
        let Some(strip) = self
            .outline
            .iter_mut()
            .find(|s| s.layer.wl_surface() == layer.wl_surface())
        else {
            return false;
        };
        if strip.buffer.is_some() {
            return true;
        }
        let (w, h) = (strip.rect.w as i32, strip.rect.h as i32);
        let drawn = SlotPool::new(strip.pixels.len(), &self.shm)
            .map_err(|e| e.to_string())
            .and_then(|mut pool| {
                let (buffer, canvas) = pool
                    .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
                    .map_err(|e| e.to_string())?;
                // Argb8888 is little-endian: BGRA in memory.
                canvas[..strip.pixels.len()].copy_from_slice(&strip.pixels);
                buffer
                    .attach_to(strip.layer.wl_surface())
                    .map_err(|e| e.to_string())?;
                Ok((pool, buffer))
            });
        match drawn {
            Ok(held) => {
                strip.layer.wl_surface().damage_buffer(0, 0, w, h);
                strip.layer.commit();
                strip.buffer = Some(held);
            }
            Err(e) => log::warn!("recording: an outline strip was not drawn: {e}"),
        }
        true
    }

    /// The compositor took a strip down (its monitor went). False when
    /// `layer` is none of them.
    pub(super) fn outline_closed(&mut self, layer: &LayerSurface) -> bool {
        let before = self.outline.len();
        self.outline
            .retain(|s| s.layer.wl_surface() != layer.wl_surface());
        self.outline.len() != before
    }
}
