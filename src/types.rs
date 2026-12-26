use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// Axis-aligned rectangle in global virtual desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x.saturating_add_unsigned(self.width)
    }

    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add_unsigned(self.height)
    }

    #[must_use]
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        if self.is_empty() {
            return false;
        }
        let x64 = x as i64;
        let y64 = y as i64;
        let left = self.x as i64;
        let top = self.y as i64;
        x64 >= left
            && x64 < left + self.width as i64
            && y64 >= top
            && y64 < top + self.height as i64
    }

    #[must_use]
    pub const fn to_global(&self, local_x: i32, local_y: i32) -> (i32, i32) {
        (
            self.x.saturating_add(local_x),
            self.y.saturating_add(local_y),
        )
    }

    #[must_use]
    pub const fn to_local(&self, global_x: i32, global_y: i32) -> (i32, i32) {
        (
            global_x.saturating_sub(self.x),
            global_y.saturating_sub(self.y),
        )
    }
}

impl From<xcap::Rect> for Rect {
    fn from(r: xcap::Rect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

impl From<Rect> for xcap::Rect {
    fn from(r: Rect) -> Self {
        Self::new(r.x, r.y, r.width, r.height)
    }
}

impl From<enigo::Rect> for Rect {
    fn from(r: enigo::Rect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width.max(0) as u32,
            height: r.height.max(0) as u32,
        }
    }
}

/// Metadata describing an active physical/virtual monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub friendly_name: String,
    pub bounds: Rect,
    pub is_primary: bool,
    pub is_builtin: bool,
    pub scale_factor: f32,
    pub rotation: f32,
    pub frequency: f32,
}

/// Metadata describing a top-level application window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u32,
    pub pid: u32,
    pub app_name: String,
    pub title: String,
    pub monitor_id: Option<u32>,
    pub monitor_name: Option<String>,
    pub bounds: Rect,
    pub z: Option<i32>,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
}

/// Global mouse cursor location along with the monitor it currently occupies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPosition {
    pub x: i32,
    pub y: i32,
    pub monitor_id: Option<u32>,
    pub monitor_name: Option<String>,
}

/// Mouse button for click / press / release / drag operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl From<MouseButton> for enigo::Button {
    fn from(button: MouseButton) -> Self {
        match button {
            MouseButton::Left => Self::Left,
            MouseButton::Right => Self::Right,
            MouseButton::Middle => Self::Middle,
            MouseButton::Back => Self::Back,
            MouseButton::Forward => Self::Forward,
        }
    }
}

/// Direction for key or mouse button actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyDirection {
    #[default]
    Click,
    Press,
    Release,
}

impl From<KeyDirection> for enigo::Direction {
    fn from(dir: KeyDirection) -> Self {
        match dir {
            KeyDirection::Click => Self::Click,
            KeyDirection::Press => Self::Press,
            KeyDirection::Release => Self::Release,
        }
    }
}

/// Encoded image format for screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// Compact lossy encoding (best default for LLM bandwidth).
    #[default]
    Jpeg,
    /// Lossless PNG encoding.
    Png,
    /// Compact WebP encoding.
    Webp,
}

impl ImageFormat {
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}

/// Encoding and downscaling options for bandwidth-efficient screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenshotOptions {
    pub format: ImageFormat,
    /// JPEG quality (`1..=100`). Ignored for lossless formats.
    pub quality: u8,
    /// Optional maximum output width; preserves aspect ratio when downscaling.
    pub max_width: Option<u32>,
    /// Optional maximum output height; preserves aspect ratio when downscaling.
    pub max_height: Option<u32>,
}

impl Default for ScreenshotOptions {
    fn default() -> Self {
        Self {
            format: ImageFormat::Jpeg,
            quality: 75,
            max_width: Some(1280),
            max_height: None,
        }
    }
}

impl ScreenshotOptions {
    /// Full-resolution lossless PNG without downscaling.
    #[must_use]
    pub const fn full_png() -> Self {
        Self {
            format: ImageFormat::Png,
            quality: 100,
            max_width: None,
            max_height: None,
        }
    }
}

/// What part of the desktop to screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureTarget {
    /// Entire multi-monitor virtual desktop composited into one image.
    VirtualDesktop,
    /// Primary monitor only.
    PrimaryMonitor,
    /// Specific monitor by ID (from [`MonitorInfo::id`]).
    Monitor { id: u32 },
    /// Specific application window by ID (from [`WindowInfo::id`]).
    Window { id: u32 },
    /// Arbitrary rectangle in global virtual desktop coordinates (may span monitors).
    Region(Rect),
}

/// Encoded screenshot alongside exact coordinate-mapping metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    pub bytes: Vec<u8>,
    pub mime_type: &'static str,
    /// Encoded output image width in pixels.
    pub width: u32,
    /// Encoded output image height in pixels.
    pub height: u32,
    /// Virtual desktop rectangle represented by this screenshot.
    pub source_bounds: Rect,
    /// Native captured width before any downscaling.
    pub source_width: u32,
    /// Native captured height before any downscaling.
    pub source_height: u32,
}

impl Screenshot {
    /// Encodes the screenshot bytes as standard base64 (for MCP image blocks).
    #[must_use]
    pub fn to_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }

    /// Maps pixel coordinates `(image_x, image_y)` from this (possibly
    /// downscaled) screenshot back to global virtual desktop coordinates.
    #[must_use]
    pub fn to_desktop_coords(&self, image_x: f64, image_y: f64) -> (i32, i32) {
        map_screenshot_to_desktop(
            image_x,
            image_y,
            self.source_bounds,
            self.width,
            self.height,
        )
    }
}

/// Coordinate space used to interpret `(x, y)` inputs for pointer operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordSpace {
    /// Global virtual desktop coordinates.
    #[default]
    Global,
    /// Coordinates relative to a specific monitor's top-left corner.
    Monitor { id: u32 },
    /// Coordinates relative to a specific window's top-left corner.
    Window { id: u32 },
    /// Coordinates in pixels of a (possibly downscaled) screenshot whose
    /// desktop origin/size is `source_bounds`.
    Screenshot {
        source_bounds: Rect,
        image_width: u32,
        image_height: u32,
    },
}

/// Maps pixel coordinates `(image_x, image_y)` in an image of size
/// `(image_width, image_height)` covering `source_bounds` back to global
/// virtual desktop coordinates.
#[must_use]
pub fn map_screenshot_to_desktop(
    image_x: f64,
    image_y: f64,
    source_bounds: Rect,
    image_width: u32,
    image_height: u32,
) -> (i32, i32) {
    let scale_x = if image_width > 0 {
        f64::from(source_bounds.width) / f64::from(image_width)
    } else {
        1.0
    };
    let scale_y = if image_height > 0 {
        f64::from(source_bounds.height) / f64::from(image_height)
    } else {
        1.0
    };
    let gx = f64::from(source_bounds.x) + image_x * scale_x;
    let gy = f64::from(source_bounds.y) + image_y * scale_y;
    (gx.round() as i32, gy.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_downscaled_screenshot_coords_to_desktop() {
        // 4K monitor at (3840, -574) of size 1440x2560 downscaled to 720x1280 (0.5x)
        let bounds = Rect::new(3840, -574, 1440, 2560);
        assert_eq!(
            map_screenshot_to_desktop(0.0, 0.0, bounds, 720, 1280),
            (3840, -574)
        );
        assert_eq!(
            map_screenshot_to_desktop(360.0, 640.0, bounds, 720, 1280),
            (4560, 706)
        );
    }
}
