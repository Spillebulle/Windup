pub mod capture;
pub mod clipboard;
pub mod colour;
pub mod config;
pub mod cosmic_shortcuts;
pub mod hotkeys;
pub mod install;
pub mod ipc;
pub mod placement;
pub mod shortcut;
pub mod steps;
pub mod tool;
pub mod update;
pub mod video;

pub use clipboard::{ClipboardContent, ClipboardEntry, ClipboardHistory, ClipboardMonitor};
pub use config::{ClipboardToolConfig, Config, PastePlainToolConfig, ThemeMode};
pub use shortcut::{Shortcut, ShortcutModifiers};
pub use tool::ToolId;
