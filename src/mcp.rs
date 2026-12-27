use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};

use crate::{
    BatchOptions, BatchStep, CaptureTarget, CoordSpace, Desktop, ImageFormat, InputController,
    KeyDirection, MouseButton, Rect, ScreenshotOptions, background, isolate::DEFAULT_ISOLATION_MS,
    screen,
};

const MAX_WAIT_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy)]
struct LastScreenshot {
    source_bounds: Rect,
    image_width: u32,
    image_height: u32,
    window_id: Option<u32>,
}

/// MCP server exposing multi-monitor desktop observation and input control.
#[derive(Clone)]
pub struct ComputerControlServer {
    input: Arc<Mutex<InputController>>,
    last_screenshot: Arc<Mutex<Option<LastScreenshot>>>,
}

impl ComputerControlServer {
    /// Creates a new MCP server connected to the host input backend.
    pub fn new() -> crate::Result<Self> {
        let input = InputController::new()?;
        Ok(Self {
            input: Arc::new(Mutex::new(input)),
            last_screenshot: Arc::new(Mutex::new(None)),
        })
    }

    fn resolve_space(
        &self,
        space: Option<&str>,
        monitor_id: Option<u32>,
        window_id: Option<u32>,
        app_query: Option<&str>,
    ) -> Result<CoordSpace, McpError> {
        match space.unwrap_or("global").to_ascii_lowercase().as_str() {
            "global" | "desktop" => Ok(CoordSpace::Global),
            "monitor" => {
                let id = monitor_id.ok_or_else(|| {
                    McpError::invalid_params("monitor_id is required when space='monitor'", None)
                })?;
                Ok(CoordSpace::Monitor { id })
            }
            "window" => {
                let id = if let Some(id) = window_id {
                    id
                } else if let Some(query) = app_query {
                    screen::find_window(query).map_err(to_mcp_err)?.id
                } else {
                    return Err(McpError::invalid_params(
                        "window_id or app_query is required when space='window'",
                        None,
                    ));
                };
                Ok(CoordSpace::Window { id })
            }
            "last_screenshot" | "screenshot" => {
                let guard = self.last_screenshot.lock().map_err(poison_err)?;
                let last = guard.ok_or_else(|| {
                    McpError::invalid_params(
                        "no previous screenshot recorded; call `screenshot` first",
                        None,
                    )
                })?;
                Ok(CoordSpace::Screenshot {
                    source_bounds: last.source_bounds,
                    image_width: last.image_width,
                    image_height: last.image_height,
                })
            }
            other => Err(McpError::invalid_params(
                format!(
                    "invalid space '{other}'; expected 'global', 'monitor', 'window', or 'last_screenshot'"
                ),
                None,
            )),
        }
    }

    fn resolve_background_window_id(
        &self,
        window_id: Option<u32>,
        app_query: Option<&str>,
    ) -> Result<u32, McpError> {
        if let Some(id) = window_id {
            return Ok(id);
        }
        if let Some(query) = app_query {
            return Ok(screen::find_window(query).map_err(to_mcp_err)?.id);
        }
        if let Some(last) = *self.last_screenshot.lock().map_err(poison_err)?
            && let Some(id) = last.window_id
        {
            return Ok(id);
        }
        Err(McpError::invalid_params(
            "background=true requires window_id, app_query, or a preceding target='window' screenshot",
            None,
        ))
    }
}

fn to_mcp_err(err: crate::Error) -> McpError {
    match err {
        crate::Error::InvalidArgument(_)
        | crate::Error::InvalidKey(_)
        | crate::Error::MonitorNotFound(_)
        | crate::Error::WindowNotFound(_) => McpError::invalid_params(err.to_string(), None),
        other => McpError::internal_error(other.to_string(), None),
    }
}

fn poison_err<T>(_: std::sync::PoisonError<T>) -> McpError {
    McpError::internal_error("internal lock poisoned", None)
}

fn join_err(err: tokio::task::JoinError) -> McpError {
    McpError::internal_error(format!("worker task failed: {err}"), None)
}

fn json_result<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| McpError::internal_error(format!("failed to serialize output: {e}"), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn parse_button(button: Option<&str>) -> Result<MouseButton, McpError> {
    match button.unwrap_or("left").to_ascii_lowercase().as_str() {
        "left" | "l" => Ok(MouseButton::Left),
        "right" | "r" => Ok(MouseButton::Right),
        "middle" | "m" => Ok(MouseButton::Middle),
        "back" => Ok(MouseButton::Back),
        "forward" => Ok(MouseButton::Forward),
        other => Err(McpError::invalid_params(
            format!("invalid mouse button '{other}'; expected left, right, middle, back, forward"),
            None,
        )),
    }
}

fn parse_direction(direction: Option<&str>) -> Result<KeyDirection, McpError> {
    match direction.unwrap_or("click").to_ascii_lowercase().as_str() {
        "click" | "tap" => Ok(KeyDirection::Click),
        "press" | "down" => Ok(KeyDirection::Press),
        "release" | "up" => Ok(KeyDirection::Release),
        other => Err(McpError::invalid_params(
            format!("invalid direction '{other}'; expected click, press, or release"),
            None,
        )),
    }
}

fn parse_format(format: Option<&str>) -> Result<ImageFormat, McpError> {
    match format.unwrap_or("jpeg").to_ascii_lowercase().as_str() {
        "jpeg" | "jpg" => Ok(ImageFormat::Jpeg),
        "png" => Ok(ImageFormat::Png),
        "webp" => Ok(ImageFormat::Webp),
        other => Err(McpError::invalid_params(
            format!("invalid image format '{other}'; expected jpeg, png, or webp"),
            None,
        )),
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ListWindowsParams {
    /// Include minimized windows (default: false).
    #[serde(default)]
    include_minimized: bool,
    /// Optional case-insensitive substring matching app name or window title.
    filter: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct RegionParam {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ScreenshotParams {
    /// What to capture: "primary" (default), "desktop" (all monitors), "monitor", "window", or "region".
    target: Option<String>,
    /// Target monitor ID when target="monitor".
    monitor_id: Option<u32>,
    /// Target window ID when target="window".
    window_id: Option<u32>,
    /// Case-insensitive app name or title substring when target="window" (alternative to window_id).
    app_query: Option<String>,
    /// Virtual desktop rectangle when target="region".
    region: Option<RegionParam>,
    /// Image format: "jpeg" (default, smallest), "webp", or "png" (lossless).
    format: Option<String>,
    /// JPEG quality 1..=100 (default: 75).
    quality: Option<u8>,
    /// Maximum output width in pixels to save bandwidth (default: 1280; set 0 for native resolution).
    max_width: Option<u32>,
    /// Maximum output height in pixels (optional; set 0 for unlimited).
    max_height: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct FocusWindowParams {
    /// Exact window ID (from `list_windows`).
    window_id: Option<u32>,
    /// Case-insensitive substring matching app name or title (alternative to window_id).
    app_query: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct MoveMouseParams {
    /// Target X coordinate (or horizontal delta if relative=true).
    x: f64,
    /// Target Y coordinate (or vertical delta if relative=true).
    y: f64,
    /// Treat (x, y) as a relative pixel offset from the current cursor position (default: false).
    #[serde(default)]
    relative: bool,
    /// Coordinate space when relative=false: "global" (default), "monitor", "window", or "last_screenshot".
    space: Option<String>,
    /// Monitor ID when space="monitor".
    monitor_id: Option<u32>,
    /// Window ID when space="window" or background=true.
    window_id: Option<u32>,
    /// App/title query when space="window" or background=true.
    app_query: Option<String>,
    /// Post directly to target window without moving the real cursor or stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ClickParams {
    /// Optional X coordinate to move to before clicking.
    x: Option<f64>,
    /// Optional Y coordinate to move to before clicking.
    y: Option<f64>,
    /// Coordinate space for (x, y): "global" (default), "monitor", "window", or "last_screenshot".
    space: Option<String>,
    /// Monitor ID when space="monitor".
    monitor_id: Option<u32>,
    /// Window ID when space="window" or background=true.
    window_id: Option<u32>,
    /// App/title query when space="window" or background=true.
    app_query: Option<String>,
    /// Mouse button: "left" (default), "right", "middle", "back", or "forward".
    button: Option<String>,
    /// Action: "click" (default), "press", or "release".
    action: Option<String>,
    /// Number of clicks when action="click" (e.g. 2 for double-click, default: 1).
    count: Option<u8>,
    /// Post directly to target window without moving the real cursor or stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct DragParams {
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    /// Coordinate space: "global" (default), "monitor", "window", or "last_screenshot".
    space: Option<String>,
    monitor_id: Option<u32>,
    window_id: Option<u32>,
    app_query: Option<String>,
    /// Mouse button to hold during drag (default: "left").
    button: Option<String>,
    /// Number of interpolation steps (default: 15).
    steps: Option<u32>,
    /// Post directly to target window without moving the real cursor or stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ScrollParams {
    /// Horizontal scroll amount (positive = right, negative = left).
    #[serde(default)]
    delta_x: i32,
    /// Vertical scroll amount (positive = down, negative = up).
    #[serde(default)]
    delta_y: i32,
    /// Use high-resolution / pixel smooth scrolling when supported (default: false).
    #[serde(default)]
    smooth: bool,
    /// Optional X coordinate to move cursor to before scrolling.
    x: Option<f64>,
    /// Optional Y coordinate to move cursor to before scrolling.
    y: Option<f64>,
    /// Coordinate space for optional (x, y).
    space: Option<String>,
    monitor_id: Option<u32>,
    window_id: Option<u32>,
    app_query: Option<String>,
    /// Post directly to target window without moving the real cursor or stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct TypeTextParams {
    /// Text string to type (supports Unicode).
    text: String,
    /// Target window ID (focuses window unless background=true).
    window_id: Option<u32>,
    /// Target app/title substring (focuses window unless background=true).
    app_query: Option<String>,
    /// Post text directly to target window without stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct PressKeyParams {
    /// Key name such as "enter", "tab", "escape", "backspace", "f5", "up", "ctrl", or a single character like "a".
    key: String,
    /// Direction: "click" (default), "press", or "release".
    direction: Option<String>,
    /// Optional target window ID (focuses window unless background=true).
    window_id: Option<u32>,
    /// Optional target app/title substring (focuses window unless background=true).
    app_query: Option<String>,
    /// Post key directly to target window without stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct HotkeyParams {
    /// Sequence of keys where preceding keys are held while the last key is clicked (e.g. ["ctrl", "c"] or ["ctrl", "shift", "p"]).
    keys: Vec<String>,
    /// Optional target window ID (focuses window unless background=true).
    window_id: Option<u32>,
    /// Optional target app/title substring (focuses window unless background=true).
    app_query: Option<String>,
    /// Post hotkey directly to target window without stealing focus (Windows, default: false).
    #[serde(default)]
    background: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct WaitParams {
    /// Duration to wait in milliseconds (clamped to 30000 ms).
    ms: u64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct BatchParams {
    /// Queued actions to execute in one atomic burst (focus, move, click, drag, scroll, type, key, hotkey, wait).
    steps: Vec<BatchStep>,
    /// Restore the previously focused window after the burst completes (default: true).
    #[serde(default = "default_true")]
    restore_focus: bool,
    /// Restore the previous cursor position after the burst completes (default: true).
    #[serde(default = "default_true")]
    restore_cursor: bool,
    /// Ignore physical keyboard & mouse input during the burst so user input doesn't bleed into the target app; auto-releases after max_isolation_ms (default: true).
    #[serde(default = "default_true")]
    isolate_input: bool,
    /// Hard safety timeout in milliseconds before physical input isolation auto-releases (default: 2000 ms, max: 5000 ms).
    max_isolation_ms: Option<u64>,
}

#[tool_router]
impl ComputerControlServer {
    #[tool(
        description = "List all connected monitors (primary first), the combined virtual desktop bounds, and the current cursor position."
    )]
    async fn list_monitors(&self) -> Result<CallToolResult, McpError> {
        let input = Arc::clone(&self.input);
        let payload = tokio::task::spawn_blocking(move || {
            let monitors = screen::list_monitors().map_err(to_mcp_err)?;
            let virtual_display = screen::virtual_display().map_err(to_mcp_err)?;
            let cursor = input.lock().map_err(poison_err)?.cursor_position().ok();
            Ok::<_, McpError>(serde_json::json!({
                "virtual_display": virtual_display,
                "cursor": cursor,
                "monitors": monitors,
            }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "List open application windows with their IDs, app names, titles, bounds, monitor, and focus state."
    )]
    async fn list_windows(
        &self,
        Parameters(params): Parameters<ListWindowsParams>,
    ) -> Result<CallToolResult, McpError> {
        let windows = tokio::task::spawn_blocking(move || {
            screen::list_windows(params.include_minimized, params.filter.as_deref())
                .map_err(to_mcp_err)
        })
        .await
        .map_err(join_err)??;

        json_result(&serde_json::json!({ "windows": windows }))
    }

    #[tool(
        description = "Capture a screenshot of the primary monitor, entire multi-monitor desktop, a specific monitor, a specific application window, or an arbitrary desktop region. Defaults to JPEG (q=75, max_width=1280) to save bandwidth. Records source_bounds so subsequent mouse actions can use space='last_screenshot'."
    )]
    async fn screenshot(
        &self,
        Parameters(params): Parameters<ScreenshotParams>,
    ) -> Result<CallToolResult, McpError> {
        let format = parse_format(params.format.as_deref())?;
        let quality = params.quality.unwrap_or(75).clamp(1, 100);
        let max_width = match params.max_width {
            Some(0) => None,
            Some(w) => Some(w),
            None => Some(1280),
        };
        let max_height = params.max_height.filter(|&h| h > 0);
        let options = ScreenshotOptions {
            format,
            quality,
            max_width,
            max_height,
        };

        let target_kind = params
            .target
            .as_deref()
            .unwrap_or("primary")
            .to_ascii_lowercase();
        let last_screenshot = Arc::clone(&self.last_screenshot);
        let input = Arc::clone(&self.input);

        let (shot, cursor) = tokio::task::spawn_blocking(move || {
            let target = match target_kind.as_str() {
                "desktop" | "all" | "virtual" | "virtual_desktop" => CaptureTarget::VirtualDesktop,
                "primary" | "main" => CaptureTarget::PrimaryMonitor,
                "monitor" => {
                    let id = params.monitor_id.ok_or_else(|| {
                        McpError::invalid_params("monitor_id is required for target='monitor'", None)
                    })?;
                    CaptureTarget::Monitor { id }
                }
                "window" | "app" => {
                    let id = if let Some(id) = params.window_id {
                        id
                    } else if let Some(ref query) = params.app_query {
                        screen::find_window(query).map_err(to_mcp_err)?.id
                    } else {
                        return Err(McpError::invalid_params(
                            "window_id or app_query is required for target='window'",
                            None,
                        ));
                    };
                    CaptureTarget::Window { id }
                }
                "region" => {
                    let r = params.region.ok_or_else(|| {
                        McpError::invalid_params("region is required for target='region'", None)
                    })?;
                    CaptureTarget::Region(Rect::new(r.x, r.y, r.width, r.height))
                }
                other => {
                    return Err(McpError::invalid_params(
                        format!(
                            "invalid target '{other}'; expected 'primary', 'desktop', 'monitor', 'window', or 'region'"
                        ),
                        None,
                    ));
                }
            };

            let shot = screen::capture(target, &options).map_err(to_mcp_err)?;
            let captured_window_id = match target {
                CaptureTarget::Window { id } => Some(id),
                _ => None,
            };
            *last_screenshot.lock().map_err(poison_err)? = Some(LastScreenshot {
                source_bounds: shot.source_bounds,
                image_width: shot.width,
                image_height: shot.height,
                window_id: captured_window_id,
            });
            let cursor = input
                .lock()
                .map_err(poison_err)?
                .cursor_position()
                .ok();
            Ok::<_, McpError>((shot, cursor))
        })
        .await
        .map_err(join_err)??;

        let metadata = serde_json::json!({
            "mime_type": shot.mime_type,
            "byte_size": shot.bytes.len(),
            "image_width": shot.width,
            "image_height": shot.height,
            "source_width": shot.source_width,
            "source_height": shot.source_height,
            "source_bounds": shot.source_bounds,
            "cursor": cursor,
            "hint": "Pass space='last_screenshot' with (x, y) in image pixel coordinates to click directly on this screenshot."
        });

        let metadata_text = serde_json::to_string_pretty(&metadata).map_err(|e| {
            McpError::internal_error(format!("failed to serialize metadata: {e}"), None)
        })?;

        Ok(CallToolResult::success(vec![
            ContentBlock::text(metadata_text),
            ContentBlock::image(shot.to_base64(), shot.mime_type),
        ]))
    }

    #[tool(
        description = "Bring a window to the foreground (restoring it if minimized) by window_id or app_query."
    )]
    async fn focus_window(
        &self,
        Parameters(params): Parameters<FocusWindowParams>,
    ) -> Result<CallToolResult, McpError> {
        let info = tokio::task::spawn_blocking(move || {
            let win = if let Some(id) = params.window_id {
                screen::list_windows(true, None)
                    .map_err(to_mcp_err)?
                    .into_iter()
                    .find(|w| w.id == id)
                    .ok_or_else(|| {
                        McpError::invalid_params(format!("window id {id} not found"), None)
                    })?
            } else if let Some(ref query) = params.app_query {
                screen::find_window(query).map_err(to_mcp_err)?
            } else {
                return Err(McpError::invalid_params(
                    "window_id or app_query is required",
                    None,
                ));
            };
            screen::focus_window(win.id).map_err(to_mcp_err)?;
            Ok::<_, McpError>(win)
        })
        .await
        .map_err(join_err)??;

        json_result(&serde_json::json!({ "focused": info }))
    }

    #[tool(
        description = "Get the current mouse cursor position in global virtual desktop coordinates and which monitor it is on."
    )]
    async fn get_cursor_position(&self) -> Result<CallToolResult, McpError> {
        let input = Arc::clone(&self.input);
        let pos = tokio::task::spawn_blocking(move || {
            input
                .lock()
                .map_err(poison_err)?
                .cursor_position()
                .map_err(to_mcp_err)
        })
        .await
        .map_err(join_err)??;

        json_result(&pos)
    }

    #[tool(
        description = "Move the mouse cursor. Supports global coordinates, relative deltas, monitor-local, window-local, last_screenshot pixel coordinates, and background=true (posts directly to target window without moving the real cursor)."
    )]
    async fn move_mouse(
        &self,
        Parameters(params): Parameters<MoveMouseParams>,
    ) -> Result<CallToolResult, McpError> {
        let server = self.clone();
        let payload = tokio::task::spawn_blocking(move || {
            if params.background {
                if params.relative {
                    return Err(McpError::invalid_params(
                        "relative=true cannot be combined with background=true",
                        None,
                    ));
                }
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let space = server.resolve_space(
                    params.space.as_deref(),
                    params.monitor_id,
                    params.window_id,
                    params.app_query.as_deref(),
                )?;
                let res = background::move_mouse(window_id, params.x, params.y, space)
                    .map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::to_value(res).unwrap_or_default());
            }
            if params.relative {
                let pos = server
                    .input
                    .lock()
                    .map_err(poison_err)?
                    .move_mouse(params.x.round() as i32, params.y.round() as i32, true)
                    .map_err(to_mcp_err)?;
                return Ok(serde_json::to_value(pos).unwrap_or_default());
            }
            let space = server.resolve_space(
                params.space.as_deref(),
                params.monitor_id,
                params.window_id,
                params.app_query.as_deref(),
            )?;
            let pos = server
                .input
                .lock()
                .map_err(poison_err)?
                .move_mouse_in_space(params.x, params.y, space)
                .map_err(to_mcp_err)?;
            Ok(serde_json::to_value(pos).unwrap_or_default())
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Click, press, or release a mouse button. If (x, y) are provided, moves there first (supports space='global'|'monitor'|'window'|'last_screenshot' and background=true to click a window without moving the real cursor or stealing focus)."
    )]
    async fn click(
        &self,
        Parameters(params): Parameters<ClickParams>,
    ) -> Result<CallToolResult, McpError> {
        let button = parse_button(params.button.as_deref())?;
        let action = parse_direction(params.action.as_deref())?;
        let count = params.count.unwrap_or(1);
        let server = self.clone();

        let payload = tokio::task::spawn_blocking(move || {
            if params.background {
                let (Some(x), Some(y)) = (params.x, params.y) else {
                    return Err(McpError::invalid_params(
                        "x and y are required when background=true",
                        None,
                    ));
                };
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let space = server.resolve_space(
                    params.space.as_deref(),
                    params.monitor_id,
                    params.window_id,
                    params.app_query.as_deref(),
                )?;
                let res = background::click(window_id, x, y, space, button, action, count)
                    .map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::json!({
                    "background": res,
                    "button": button,
                    "action": action,
                    "count": count,
                }));
            }

            let space = if params.x.is_some() || params.y.is_some() {
                let (Some(x), Some(y)) = (params.x, params.y) else {
                    return Err(McpError::invalid_params(
                        "both x and y must be provided together",
                        None,
                    ));
                };
                let space = server.resolve_space(
                    params.space.as_deref(),
                    params.monitor_id,
                    params.window_id,
                    params.app_query.as_deref(),
                )?;
                Some((x, y, space))
            } else {
                None
            };

            let mut guard = server.input.lock().map_err(poison_err)?;
            if let Some((x, y, space)) = space {
                guard.move_mouse_in_space(x, y, space).map_err(to_mcp_err)?;
            }
            match action {
                KeyDirection::Click => guard.click(button, count).map_err(to_mcp_err)?,
                KeyDirection::Press | KeyDirection::Release => {
                    guard.mouse_button(button, action).map_err(to_mcp_err)?;
                }
            }
            let pos = guard.cursor_position().map_err(to_mcp_err)?;
            Ok(serde_json::json!({
                "cursor": pos,
                "button": button,
                "action": action,
                "count": count,
            }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Smoothly drag the mouse from (from_x, from_y) to (to_x, to_y) while holding a mouse button (supports background=true)."
    )]
    async fn drag(
        &self,
        Parameters(params): Parameters<DragParams>,
    ) -> Result<CallToolResult, McpError> {
        let button = parse_button(params.button.as_deref())?;
        let steps = params.steps.unwrap_or(15);
        let server = self.clone();

        let payload = tokio::task::spawn_blocking(move || {
            let space = server.resolve_space(
                params.space.as_deref(),
                params.monitor_id,
                params.window_id,
                params.app_query.as_deref(),
            )?;
            if params.background {
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let res = background::drag(
                    window_id,
                    (params.from_x, params.from_y),
                    (params.to_x, params.to_y),
                    space,
                    button,
                    steps,
                )
                .map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::to_value(res).unwrap_or_default());
            }
            let from =
                crate::resolve_coords(params.from_x, params.from_y, space).map_err(to_mcp_err)?;
            let to = crate::resolve_coords(params.to_x, params.to_y, space).map_err(to_mcp_err)?;
            let pos = server
                .input
                .lock()
                .map_err(poison_err)?
                .drag(from, to, button, steps)
                .map_err(to_mcp_err)?;
            Ok(serde_json::to_value(pos).unwrap_or_default())
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Scroll the mouse wheel vertically (delta_y: positive=down, negative=up) and/or horizontally (delta_x: positive=right, negative=left). Supports background=true."
    )]
    async fn scroll(
        &self,
        Parameters(params): Parameters<ScrollParams>,
    ) -> Result<CallToolResult, McpError> {
        let server = self.clone();
        let payload = tokio::task::spawn_blocking(move || {
            let target = if params.x.is_some() || params.y.is_some() {
                let (Some(x), Some(y)) = (params.x, params.y) else {
                    return Err(McpError::invalid_params(
                        "both x and y must be provided together",
                        None,
                    ));
                };
                let space = server.resolve_space(
                    params.space.as_deref(),
                    params.monitor_id,
                    params.window_id,
                    params.app_query.as_deref(),
                )?;
                Some((x, y, space))
            } else {
                None
            };

            if params.background {
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let res = background::scroll(window_id, target, params.delta_x, params.delta_y)
                    .map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::json!({
                    "scrolled": true,
                    "delta_x": params.delta_x,
                    "delta_y": params.delta_y,
                    "background": res,
                }));
            }

            let mut guard = server.input.lock().map_err(poison_err)?;
            if let Some((x, y, space)) = target {
                guard.move_mouse_in_space(x, y, space).map_err(to_mcp_err)?;
            }
            guard
                .scroll(params.delta_x, params.delta_y, params.smooth)
                .map_err(to_mcp_err)?;
            Ok(serde_json::json!({
                "scrolled": true,
                "delta_x": params.delta_x,
                "delta_y": params.delta_y,
            }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Type a text string (supports Unicode). Optionally targets a window via window_id or app_query (set background=true to post directly without stealing focus)."
    )]
    async fn type_text(
        &self,
        Parameters(params): Parameters<TypeTextParams>,
    ) -> Result<CallToolResult, McpError> {
        let server = self.clone();
        let len = params.text.chars().count();
        let payload = tokio::task::spawn_blocking(move || {
            if params.background {
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let res = background::type_text(window_id, &params.text).map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::json!({
                    "typed_chars": len,
                    "background": res,
                }));
            }
            if let Some(id) = params.window_id {
                screen::focus_window(id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            } else if let Some(ref query) = params.app_query {
                let win = screen::find_window(query).map_err(to_mcp_err)?;
                screen::focus_window(win.id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            }
            server
                .input
                .lock()
                .map_err(poison_err)?
                .type_text(&params.text)
                .map_err(to_mcp_err)?;
            Ok(serde_json::json!({ "typed_chars": len }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Press, release, or click a single key by name (e.g. 'enter', 'tab', 'escape', 'f5', 'up', 'a'). Supports background=true with window_id/app_query."
    )]
    async fn press_key(
        &self,
        Parameters(params): Parameters<PressKeyParams>,
    ) -> Result<CallToolResult, McpError> {
        let direction = parse_direction(params.direction.as_deref())?;
        let server = self.clone();
        let key_name = params.key.clone();
        let payload = tokio::task::spawn_blocking(move || {
            if params.background {
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let res = background::key(window_id, &key_name, direction).map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::json!({
                    "key": key_name,
                    "direction": direction,
                    "background": res,
                }));
            }
            if let Some(id) = params.window_id {
                screen::focus_window(id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            } else if let Some(ref query) = params.app_query {
                let win = screen::find_window(query).map_err(to_mcp_err)?;
                screen::focus_window(win.id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            }
            server
                .input
                .lock()
                .map_err(poison_err)?
                .key(&key_name, direction)
                .map_err(to_mcp_err)?;
            Ok(serde_json::json!({ "key": key_name, "direction": direction }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Execute a keyboard shortcut such as ['ctrl', 'c'], ['alt', 'tab'], or ['ctrl', 'shift', 'p']. Supports background=true with window_id/app_query."
    )]
    async fn hotkey(
        &self,
        Parameters(params): Parameters<HotkeyParams>,
    ) -> Result<CallToolResult, McpError> {
        let server = self.clone();
        let keys = params.keys.clone();
        let payload = tokio::task::spawn_blocking(move || {
            let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            if params.background {
                let window_id = server
                    .resolve_background_window_id(params.window_id, params.app_query.as_deref())?;
                let res = background::hotkey(window_id, &refs).map_err(to_mcp_err)?;
                return Ok::<_, McpError>(serde_json::json!({
                    "hotkey": keys,
                    "background": res,
                }));
            }
            if let Some(id) = params.window_id {
                screen::focus_window(id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            } else if let Some(ref query) = params.app_query {
                let win = screen::find_window(query).map_err(to_mcp_err)?;
                screen::focus_window(win.id).map_err(to_mcp_err)?;
                std::thread::sleep(Duration::from_millis(50));
            }
            server
                .input
                .lock()
                .map_err(poison_err)?
                .hotkey(&refs)
                .map_err(to_mcp_err)?;
            Ok(serde_json::json!({ "hotkey": keys }))
        })
        .await
        .map_err(join_err)??;

        json_result(&payload)
    }

    #[tool(
        description = "Pause for `ms` milliseconds (up to 30000 ms) to allow UI animations or applications to settle."
    )]
    async fn wait(
        &self,
        Parameters(params): Parameters<WaitParams>,
    ) -> Result<CallToolResult, McpError> {
        let ms = params.ms.min(MAX_WAIT_MS);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        json_result(&serde_json::json!({ "waited_ms": ms }))
    }

    #[tool(
        description = "Execute a queued batch of actions (focus, click, type, key, hotkey, scroll, drag, wait) in one fast atomic burst while temporarily ignoring physical keyboard/mouse input (auto-releases after 2s safety timeout) and restoring the previous foreground window and cursor position."
    )]
    async fn batch(
        &self,
        Parameters(params): Parameters<BatchParams>,
    ) -> Result<CallToolResult, McpError> {
        let last_screenshot = Arc::clone(&self.last_screenshot);
        let report = tokio::task::spawn_blocking(move || {
            let last_shot = last_screenshot
                .lock()
                .map_err(poison_err)?
                .map(|s| (s.source_bounds, s.image_width, s.image_height));
            let options = BatchOptions {
                restore_focus: params.restore_focus,
                restore_cursor: params.restore_cursor,
                isolate_input: params.isolate_input,
                max_isolation_ms: params.max_isolation_ms.unwrap_or(DEFAULT_ISOLATION_MS),
            };
            let mut desktop = Desktop::new().map_err(to_mcp_err)?;
            desktop
                .run_batch(&params.steps, options, last_shot)
                .map_err(to_mcp_err)
        })
        .await
        .map_err(join_err)??;

        json_result(&report)
    }
}

#[tool_handler]
impl ServerHandler for ComputerControlServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "computer-control",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Desktop control MCP server for multi-monitor mouse, keyboard, window focus, and \
                 bandwidth-aware screenshots. Call `list_monitors` or `list_windows` to discover \
                 targets, `screenshot` with target='window'|'monitor'|'primary'|'desktop'|'region' \
                 to inspect the UI, and `click`/`move_mouse`/`drag` with space='last_screenshot' \
                 to target pixels directly on the most recent screenshot.",
            )
    }
}
