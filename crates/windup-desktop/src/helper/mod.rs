//! Windows: the elevated helper, which lets Windup's shortcuts, Steps'
//! clicks and its paste reach windows that run as administrator. The pure
//! parts are `windup_core::helper`; the design is
//! `docs/superpowers/specs/2026-12-16-admin-windows-helper-design.md`.

use std::sync::atomic::AtomicU32;

pub mod link;
mod pipe;
pub mod serve;
pub mod task;
pub mod win;

/// When the helper last saw input that was not injected (`GetTickCount`
/// milliseconds): a key going down, a mouse button going up.
pub static LAST_INPUT: AtomicU32 = AtomicU32::new(0);
