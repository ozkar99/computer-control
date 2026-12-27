//! Cross-platform desktop control library and MCP server.
//!
//! Combines multi-monitor mouse & keyboard simulation (`enigo`) with
//! bandwidth-aware screen, monitor, region, and application window capture
//! (`xcap`).

pub mod background;
mod desktop;
mod error;
mod input;
pub mod isolate;
pub mod keys;
pub mod screen;
mod types;

#[cfg(feature = "mcp")]
pub mod mcp;

pub use background::BackgroundInputResult;
pub use desktop::{BatchOptions, BatchReport, BatchStep, Desktop, IsolatedRestoreOutcome};
pub use error::{Error, Result};
pub use input::{InputController, resolve_coords};
pub use isolate::{InputIsolationGuard, IsolationStats};
pub use types::{
    CaptureTarget, CoordSpace, CursorPosition, ImageFormat, KeyDirection, MonitorInfo, MouseButton,
    Rect, Screenshot, ScreenshotOptions, WindowInfo, map_screenshot_to_desktop,
};
