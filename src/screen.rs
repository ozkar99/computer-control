use std::io::Cursor;

use xcap::image::{
    DynamicImage, ImageFormat as ImgFormat, RgbaImage,
    codecs::jpeg::JpegEncoder,
    imageops::{FilterType, resize},
};

use crate::{
    CaptureTarget, Error, ImageFormat, MonitorInfo, Rect, Result, Screenshot, ScreenshotOptions,
    WindowInfo,
};

/// Minimum width/height in pixels for non-minimized windows returned by
/// [`list_windows`] so invisible helper windows are filtered out.
const MIN_VISIBLE_WINDOW_DIM: u32 = 32;

/// Lists all active monitors (primary monitor first).
pub fn list_monitors() -> Result<Vec<MonitorInfo>> {
    let monitors = xcap::Monitor::all()?;
    let mut result = Vec::with_capacity(monitors.len());
    for m in monitors {
        result.push(MonitorInfo {
            id: m.id()?,
            name: m.name().unwrap_or_default(),
            friendly_name: m.friendly_name().unwrap_or_default(),
            bounds: m.bounds()?.into(),
            is_primary: m.is_primary().unwrap_or(false),
            is_builtin: m.is_builtin().unwrap_or(false),
            scale_factor: m.scale_factor().unwrap_or(1.0),
            rotation: m.rotation().unwrap_or(0.0),
            frequency: m.frequency().unwrap_or(0.0),
        });
    }
    Ok(result)
}

/// Returns the bounding rectangle enclosing all active monitors.
pub fn virtual_display() -> Result<Rect> {
    Ok(xcap::Monitor::virtual_display()?.into())
}

/// Lists application windows, optionally including minimized windows and/or
/// filtering by a case-insensitive substring matching `app_name` or `title`.
pub fn list_windows(include_minimized: bool, filter: Option<&str>) -> Result<Vec<WindowInfo>> {
    let query = filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let windows = xcap::Window::all()?;
    let mut result = Vec::new();

    for w in windows {
        let is_minimized = w.is_minimized().unwrap_or(false);
        if !include_minimized && is_minimized {
            continue;
        }

        let bounds: Rect = match w.bounds() {
            Ok(b) => b.into(),
            Err(_) => continue,
        };
        if !is_minimized
            && (bounds.width < MIN_VISIBLE_WINDOW_DIM || bounds.height < MIN_VISIBLE_WINDOW_DIM)
        {
            continue;
        }

        let app_name = w.app_name().unwrap_or_default();
        let title = w.title().unwrap_or_default();
        if app_name.is_empty() && title.is_empty() {
            continue;
        }

        if let Some(ref q) = query {
            let matches_app = app_name.to_lowercase().contains(q);
            let matches_title = title.to_lowercase().contains(q);
            if !matches_app && !matches_title {
                continue;
            }
        }

        let current_monitor = w.current_monitor().ok();
        let monitor_id = current_monitor.as_ref().and_then(|m| m.id().ok());
        let monitor_name = current_monitor
            .as_ref()
            .and_then(|m| m.friendly_name().ok().or_else(|| m.name().ok()));

        result.push(WindowInfo {
            id: w.id()?,
            pid: w.pid().unwrap_or(0),
            app_name,
            title,
            monitor_id,
            monitor_name,
            bounds,
            z: w.z().ok(),
            is_focused: w.is_focused().unwrap_or(false),
            is_minimized,
            is_maximized: w.is_maximized().unwrap_or(false),
        });
    }

    Ok(result)
}

/// Finds the best matching window by case-insensitive substring on `app_name`
/// or `title` (preferring focused, then front-most visible, then minimized).
pub fn find_window(query: &str) -> Result<WindowInfo> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidArgument(
            "window search query cannot be empty".into(),
        ));
    }

    let visible = list_windows(false, Some(trimmed))?;
    if let Some(focused) = visible.iter().find(|w| w.is_focused) {
        return Ok(focused.clone());
    }
    if let Some(first) = visible.into_iter().next() {
        return Ok(first);
    }

    let all = list_windows(true, Some(trimmed))?;
    all.into_iter()
        .next()
        .ok_or_else(|| Error::WindowNotFound(format!("no window matching '{trimmed}'")))
}

/// Returns the currently focused foreground window ID, if any.
pub fn foreground_window() -> Result<Option<u32>> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            Ok(None)
        } else {
            Ok(Some(hwnd.0 as usize as u32))
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let windows = list_windows(false, None)?;
        Ok(windows.into_iter().find(|w| w.is_focused).map(|w| w.id))
    }
}

/// Brings a window to the foreground (restoring it first if minimized).
pub fn focus_window(window_id: u32) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        use std::mem::size_of;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
            SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        };

        let hwnd = HWND(window_id as usize as *mut c_void);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(Error::WindowNotFound(format!("window id {window_id}")));
        }

        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }

            if GetForegroundWindow() == hwnd {
                return Ok(());
            }

            // Fast path: try directly first.
            let _ = BringWindowToTop(hwnd);
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return Ok(());
            }

            // Background processes are normally blocked from stealing focus.
            // Attach to the current foreground window's input queue while
            // switching focus, then detach cleanly.
            let fg_hwnd = GetForegroundWindow();
            let fg_thread = if fg_hwnd.0.is_null() {
                0
            } else {
                GetWindowThreadProcessId(fg_hwnd, None)
            };
            let cur_thread = GetCurrentThreadId();
            let target_thread = GetWindowThreadProcessId(hwnd, None);

            let attached_fg = fg_thread != 0
                && fg_thread != cur_thread
                && AttachThreadInput(cur_thread, fg_thread, true).as_bool();
            let attached_target = target_thread != 0
                && target_thread != cur_thread
                && target_thread != fg_thread
                && AttachThreadInput(cur_thread, target_thread, true).as_bool();

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);

            if attached_target {
                let _ = AttachThreadInput(cur_thread, target_thread, false);
            }
            if attached_fg {
                let _ = AttachThreadInput(cur_thread, fg_thread, false);
            }

            if GetForegroundWindow() == hwnd {
                return Ok(());
            }

            // Fallback: a brief Alt tap satisfies Windows' foreground lock
            // check when the foreground app is a fullscreen window.
            let alt_inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_MENU,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_MENU,
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
            ];
            let _ = SendInput(&alt_inputs, size_of::<INPUT>() as i32);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }

        if unsafe { GetForegroundWindow() } != hwnd {
            return Err(Error::Platform(format!(
                "could not bring window {window_id} to foreground (the current foreground app may be elevated or locking focus)"
            )));
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = window_id;
        Err(Error::Unsupported(
            "focus_window is currently only implemented on Windows",
        ))
    }
}

/// Captures a screenshot of the specified [`CaptureTarget`], optionally
/// downscaling and encoding it according to [`ScreenshotOptions`].
pub fn capture(target: CaptureTarget, options: &ScreenshotOptions) -> Result<Screenshot> {
    let (rgba, source_bounds) = capture_raw(target)?;
    let source_width = rgba.width();
    let source_height = rgba.height();

    let (out_w, out_h) = compute_scaled_dimensions(
        source_width,
        source_height,
        options.max_width,
        options.max_height,
    );

    let final_rgba = if (out_w, out_h) != (source_width, source_height) {
        resize(&rgba, out_w, out_h, FilterType::Triangle)
    } else {
        rgba
    };

    let bytes = encode_image(final_rgba, options.format, options.quality)?;

    Ok(Screenshot {
        bytes,
        mime_type: options.format.mime_type(),
        width: out_w,
        height: out_h,
        source_bounds,
        source_width,
        source_height,
    })
}

fn capture_raw(target: CaptureTarget) -> Result<(RgbaImage, Rect)> {
    match target {
        CaptureTarget::VirtualDesktop => {
            let bounds: Rect = xcap::Monitor::virtual_display()?.into();
            let image = xcap::Monitor::capture_all()?;
            Ok((image, bounds))
        }
        CaptureTarget::PrimaryMonitor => {
            let monitor = xcap::Monitor::primary()?;
            let bounds: Rect = monitor.bounds()?.into();
            let image = monitor.capture_image()?;
            Ok((image, bounds))
        }
        CaptureTarget::Monitor { id } => {
            let monitor = xcap::Monitor::from_id(id)
                .map_err(|_| Error::MonitorNotFound(format!("monitor id {id}")))?;
            let bounds: Rect = monitor.bounds()?.into();
            let image = monitor.capture_image()?;
            Ok((image, bounds))
        }
        CaptureTarget::Window { id } => {
            let window = xcap::Window::all()?
                .into_iter()
                .find(|w| w.id().ok() == Some(id))
                .ok_or_else(|| Error::WindowNotFound(format!("window id {id}")))?;
            if window.is_minimized().unwrap_or(false) {
                return Err(Error::InvalidArgument(format!(
                    "window {id} is minimized; focus it before capturing"
                )));
            }
            let bounds: Rect = window.bounds()?.into();
            let image = window.capture_image()?;
            Ok((image, bounds))
        }
        CaptureTarget::Region(rect) => {
            if rect.is_empty() {
                return Err(Error::InvalidArgument(
                    "capture region must have positive width and height".into(),
                ));
            }
            let image =
                xcap::Monitor::capture_virtual_region(rect.x, rect.y, rect.width, rect.height)?;
            Ok((image, rect))
        }
    }
}

/// Computes aspect-ratio-preserving target dimensions that never upscale.
#[must_use]
pub fn compute_scaled_dimensions(
    src_width: u32,
    src_height: u32,
    max_width: Option<u32>,
    max_height: Option<u32>,
) -> (u32, u32) {
    if src_width == 0 || src_height == 0 {
        return (src_width, src_height);
    }

    let mut scale = 1.0_f64;
    if let Some(mw) = max_width
        && mw > 0
        && src_width > mw
    {
        scale = scale.min(f64::from(mw) / f64::from(src_width));
    }
    if let Some(mh) = max_height
        && mh > 0
        && src_height > mh
    {
        scale = scale.min(f64::from(mh) / f64::from(src_height));
    }

    if (scale - 1.0).abs() < f64::EPSILON {
        return (src_width, src_height);
    }

    let out_w = ((f64::from(src_width) * scale).round() as u32).max(1);
    let out_h = ((f64::from(src_height) * scale).round() as u32).max(1);
    (out_w, out_h)
}

fn encode_image(rgba: RgbaImage, format: ImageFormat, quality: u8) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgba8(rgba).to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
            encoder.encode_image(&rgb)?;
        }
        ImageFormat::Png => {
            DynamicImage::ImageRgba8(rgba).write_to(&mut buf, ImgFormat::Png)?;
        }
        ImageFormat::Webp => {
            DynamicImage::ImageRgba8(rgba).write_to(&mut buf, ImgFormat::WebP)?;
        }
    }
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_dimensions_preserving_aspect_ratio_without_upscaling() {
        assert_eq!(
            compute_scaled_dimensions(3840, 2160, Some(1280), None),
            (1280, 720)
        );
        assert_eq!(
            compute_scaled_dimensions(1440, 2560, Some(1280), Some(1280)),
            (720, 1280)
        );
        assert_eq!(
            compute_scaled_dimensions(800, 600, Some(1280), Some(1080)),
            (800, 600)
        );
    }

    #[test]
    fn encodes_jpeg_png_and_webp() {
        let img = RgbaImage::from_pixel(32, 24, xcap::image::Rgba([20, 140, 220, 255]));
        let jpg = encode_image(img.clone(), ImageFormat::Jpeg, 75).unwrap();
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);

        let png = encode_image(img.clone(), ImageFormat::Png, 100).unwrap();
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);

        let webp = encode_image(img, ImageFormat::Webp, 75).unwrap();
        assert_eq!(&webp[..4], b"RIFF");
    }
}
