use std::thread;
use std::time::{Duration, Instant};

#[cfg(feature = "mcp")]
use rmcp::schemars;
use serde::{Deserialize, Serialize};

use crate::{
    BackgroundInputResult, CaptureTarget, CoordSpace, CursorPosition, Error, InputController,
    InputIsolationGuard, IsolationStats, KeyDirection, MonitorInfo, MouseButton, Rect, Result,
    Screenshot, ScreenshotOptions, WindowInfo, background,
    isolate::{DEFAULT_ISOLATION_MS, MAX_ISOLATION_MS},
    resolve_coords, screen,
};

/// Options controlling queued burst execution with input isolation and
/// focus/cursor restoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchOptions {
    /// Restore the previously focused window after the burst completes.
    pub restore_focus: bool,
    /// Restore the previous cursor `(x, y)` position after the burst completes.
    pub restore_cursor: bool,
    /// Ignore physical keyboard & mouse input while the burst executes (allowing
    /// synthetic `SendInput` events and physical key/button releases through).
    pub isolate_input: bool,
    /// Hard safety timeout in milliseconds for input isolation (defaults to
    /// 2000 ms; clamped to 5000 ms max so physical input is always returned).
    pub max_isolation_ms: u64,
}

impl Default for BatchOptions {
    fn default() -> Self {
        Self {
            restore_focus: true,
            restore_cursor: true,
            isolate_input: true,
            max_isolation_ms: DEFAULT_ISOLATION_MS,
        }
    }
}

/// A single queued desktop action inside a [`Desktop::run_batch`] burst.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchStep {
    /// Bring a window to the foreground by `window_id` or `app` query.
    Focus {
        window_id: Option<u32>,
        app: Option<String>,
    },
    /// Move the cursor to `(x, y)` (or relative delta).
    Move {
        x: f64,
        y: f64,
        #[serde(default)]
        relative: bool,
        space: Option<String>,
        monitor_id: Option<u32>,
        window_id: Option<u32>,
        app: Option<String>,
    },
    /// Click, press, or release a mouse button (optionally moving first).
    Click {
        x: Option<f64>,
        y: Option<f64>,
        button: Option<String>,
        action: Option<String>,
        count: Option<u8>,
        space: Option<String>,
        monitor_id: Option<u32>,
        window_id: Option<u32>,
        app: Option<String>,
    },
    /// Smoothly drag from `(from_x, from_y)` to `(to_x, to_y)`.
    Drag {
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        button: Option<String>,
        steps: Option<u32>,
        space: Option<String>,
        monitor_id: Option<u32>,
        window_id: Option<u32>,
        app: Option<String>,
    },
    /// Scroll vertically (`dy`, positive = down) and/or horizontally (`dx`).
    Scroll {
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
        #[serde(default)]
        smooth: bool,
        x: Option<f64>,
        y: Option<f64>,
        space: Option<String>,
        monitor_id: Option<u32>,
        window_id: Option<u32>,
        app: Option<String>,
    },
    /// Type arbitrary Unicode text.
    Type { text: String },
    /// Click, press, or release a single named key.
    Key {
        key: String,
        direction: Option<String>,
    },
    /// Trigger a key combination such as `["ctrl", "a"]`.
    Hotkey { keys: Vec<String> },
    /// Pause for `ms` milliseconds (clamped to 10000 ms inside a batch).
    Wait { ms: u64 },
}

/// Summary returned by [`Desktop::with_isolated_restore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsolatedRestoreOutcome<T> {
    pub value: T,
    pub stats: IsolationStats,
    pub restored_window_id: Option<u32>,
    pub restored_cursor: Option<(i32, i32)>,
}

/// Summary returned after [`Desktop::run_batch`] completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchReport {
    pub steps_executed: usize,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_window_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_cursor: Option<(i32, i32)>,
    pub input_isolated: bool,
    pub blocked_key_events: u64,
    pub blocked_mouse_events: u64,
}

/// High-level facade combining multi-monitor screen/window capture with
/// mouse and keyboard control.
pub struct Desktop {
    input: InputController,
}

impl Desktop {
    /// Creates a new [`Desktop`] controller.
    pub fn new() -> Result<Self> {
        Ok(Self {
            input: InputController::new()?,
        })
    }

    /// Provides mutable access to the underlying [`InputController`].
    pub fn input_mut(&mut self) -> &mut InputController {
        &mut self.input
    }

    /// Provides shared access to the underlying [`InputController`].
    #[must_use]
    pub fn input(&self) -> &InputController {
        &self.input
    }

    /// Lists all active monitors (primary first).
    pub fn monitors(&self) -> Result<Vec<MonitorInfo>> {
        screen::list_monitors()
    }

    /// Returns the virtual desktop bounding rectangle across all monitors.
    pub fn virtual_display(&self) -> Result<Rect> {
        screen::virtual_display()
    }

    /// Lists application windows, optionally including minimized windows and/or
    /// filtering by app name or title substring.
    pub fn windows(
        &self,
        include_minimized: bool,
        filter: Option<&str>,
    ) -> Result<Vec<WindowInfo>> {
        screen::list_windows(include_minimized, filter)
    }

    /// Finds the best matching window by app name or title substring.
    pub fn find_window(&self, query: &str) -> Result<WindowInfo> {
        screen::find_window(query)
    }

    /// Brings a window to the foreground (restoring it if minimized).
    pub fn focus_window(&self, window_id: u32) -> Result<()> {
        screen::focus_window(window_id)
    }

    /// Captures a screenshot of the requested target using bandwidth-aware
    /// encoding and optional downscaling.
    pub fn screenshot(
        &self,
        target: CaptureTarget,
        options: &ScreenshotOptions,
    ) -> Result<Screenshot> {
        screen::capture(target, options)
    }

    /// Returns the current global cursor position and active monitor.
    pub fn cursor_position(&self) -> Result<CursorPosition> {
        self.input.cursor_position()
    }

    /// Moves the mouse in global coordinates (or by a relative delta).
    pub fn move_mouse(&mut self, x: i32, y: i32, relative: bool) -> Result<CursorPosition> {
        self.input.move_mouse(x, y, relative)
    }

    /// Moves the mouse using coordinates in any [`CoordSpace`].
    pub fn move_mouse_in_space(
        &mut self,
        x: f64,
        y: f64,
        space: CoordSpace,
    ) -> Result<CursorPosition> {
        self.input.move_mouse_in_space(x, y, space)
    }

    /// Moves to `(x, y)` in `space` and clicks `button` `count` times.
    pub fn click_at(
        &mut self,
        x: f64,
        y: f64,
        space: CoordSpace,
        button: MouseButton,
        count: u8,
    ) -> Result<CursorPosition> {
        let pos = self.input.move_mouse_in_space(x, y, space)?;
        self.input.click(button, count)?;
        Ok(pos)
    }

    /// Presses, releases, or clicks a mouse button at the current position.
    pub fn mouse_button(&mut self, button: MouseButton, direction: KeyDirection) -> Result<()> {
        self.input.mouse_button(button, direction)
    }

    /// Drags smoothly between two global points.
    pub fn drag(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        button: MouseButton,
        steps: u32,
    ) -> Result<CursorPosition> {
        self.input.drag(from, to, button, steps)
    }

    /// Scrolls horizontally and/or vertically.
    pub fn scroll(&mut self, delta_x: i32, delta_y: i32, smooth: bool) -> Result<()> {
        self.input.scroll(delta_x, delta_y, smooth)
    }

    /// Types Unicode text.
    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.input.type_text(text)
    }

    /// Presses, releases, or clicks a single key by name.
    pub fn key(&mut self, key_name: &str, direction: KeyDirection) -> Result<()> {
        self.input.key(key_name, direction)
    }

    /// Triggers a keyboard shortcut such as `&["ctrl", "c"]`.
    pub fn hotkey(&mut self, keys: &[&str]) -> Result<()> {
        self.input.hotkey(keys)
    }

    /// Posts a background mouse move directly to `window_id` without moving
    /// the physical cursor or stealing focus.
    pub fn background_move_mouse(
        &self,
        window_id: u32,
        x: f64,
        y: f64,
        space: CoordSpace,
    ) -> Result<BackgroundInputResult> {
        background::move_mouse(window_id, x, y, space)
    }

    /// Posts a background mouse click/press/release directly to `window_id`
    /// without moving the physical cursor or stealing focus.
    #[allow(clippy::too_many_arguments)]
    pub fn background_click(
        &self,
        window_id: u32,
        x: f64,
        y: f64,
        space: CoordSpace,
        button: MouseButton,
        direction: KeyDirection,
        count: u8,
    ) -> Result<BackgroundInputResult> {
        background::click(window_id, x, y, space, button, direction, count)
    }

    /// Posts a smooth background mouse drag directly to `window_id` without
    /// moving the physical cursor or stealing focus.
    pub fn background_drag(
        &self,
        window_id: u32,
        from: (f64, f64),
        to: (f64, f64),
        space: CoordSpace,
        button: MouseButton,
        steps: u32,
    ) -> Result<BackgroundInputResult> {
        background::drag(window_id, from, to, space, button, steps)
    }

    /// Posts background scroll wheel events directly to `window_id` without
    /// moving the physical cursor or stealing focus.
    pub fn background_scroll(
        &self,
        window_id: u32,
        position: Option<(f64, f64, CoordSpace)>,
        delta_x: i32,
        delta_y: i32,
    ) -> Result<BackgroundInputResult> {
        background::scroll(window_id, position, delta_x, delta_y)
    }

    /// Posts Unicode text directly to `window_id` without stealing focus.
    pub fn background_type_text(
        &self,
        window_id: u32,
        text: &str,
    ) -> Result<BackgroundInputResult> {
        background::type_text(window_id, text)
    }

    /// Posts a single named key directly to `window_id` without stealing focus.
    pub fn background_key(
        &self,
        window_id: u32,
        key_name: &str,
        direction: KeyDirection,
    ) -> Result<BackgroundInputResult> {
        background::key(window_id, key_name, direction)
    }

    /// Posts a key combination directly to `window_id` without stealing focus.
    pub fn background_hotkey(
        &self,
        window_id: u32,
        keys: &[&str],
    ) -> Result<BackgroundInputResult> {
        background::hotkey(window_id, keys)
    }

    /// Executes an arbitrary closure while optionally isolating physical
    /// keyboard/mouse input and saving/restoring the foreground window and
    /// cursor position — even if the closure returns an error.
    pub fn with_isolated_restore<T, F>(
        &mut self,
        options: BatchOptions,
        f: F,
    ) -> Result<IsolatedRestoreOutcome<T>>
    where
        F: FnOnce(&mut Self) -> Result<T>,
    {
        let prev_fg = if options.restore_focus {
            screen::foreground_window().ok().flatten()
        } else {
            None
        };
        let prev_cursor = if options.restore_cursor {
            self.input.cursor_position().ok().map(|c| (c.x, c.y))
        } else {
            None
        };

        let iso = if options.isolate_input {
            Some(InputIsolationGuard::start(
                true,
                true,
                options.max_isolation_ms.min(MAX_ISOLATION_MS),
            )?)
        } else {
            None
        };

        let result = f(self);

        // Restore cursor and foreground focus *before* releasing input
        // isolation so physical keystrokes/mouse moves cannot bleed into the
        // target window during the handoff back to the user's app.
        if let Some((cx, cy)) = prev_cursor {
            let _ = self.input.move_mouse(cx, cy, false);
        }
        if let Some(fg) = prev_fg {
            let _ = screen::focus_window(fg);
        }

        let stats = iso.map_or_else(IsolationStats::default, InputIsolationGuard::stop);
        let value = result?;
        Ok(IsolatedRestoreOutcome {
            value,
            stats,
            restored_window_id: prev_fg,
            restored_cursor: prev_cursor,
        })
    }

    /// Executes a queued list of [`BatchStep`]s in a single atomic burst with
    /// optional physical input isolation and focus/cursor restoration.
    pub fn run_batch(
        &mut self,
        steps: &[BatchStep],
        options: BatchOptions,
        last_screenshot: Option<(Rect, u32, u32)>,
    ) -> Result<BatchReport> {
        if steps.is_empty() {
            return Err(Error::InvalidArgument(
                "batch requires at least one step".into(),
            ));
        }

        let started = Instant::now();
        let outcome = self.with_isolated_restore(options, |desktop| {
            for step in steps {
                desktop.execute_batch_step(step, last_screenshot)?;
            }
            Ok(steps.len())
        })?;

        Ok(BatchReport {
            steps_executed: outcome.value,
            elapsed_ms: started.elapsed().as_millis() as u64,
            restored_window_id: outcome.restored_window_id,
            restored_cursor: outcome.restored_cursor,
            input_isolated: options.isolate_input,
            blocked_key_events: outcome.stats.blocked_key_events,
            blocked_mouse_events: outcome.stats.blocked_mouse_events,
        })
    }

    fn execute_batch_step(
        &mut self,
        step: &BatchStep,
        last_screenshot: Option<(Rect, u32, u32)>,
    ) -> Result<()> {
        match step {
            BatchStep::Focus { window_id, app } => {
                let id = if let Some(id) = window_id {
                    *id
                } else if let Some(query) = app {
                    screen::find_window(query)?.id
                } else {
                    return Err(Error::InvalidArgument(
                        "batch focus step requires window_id or app".into(),
                    ));
                };
                screen::focus_window(id)?;
                thread::sleep(Duration::from_millis(50));
            }
            BatchStep::Move {
                x,
                y,
                relative,
                space,
                monitor_id,
                window_id,
                app,
            } => {
                if *relative {
                    self.input
                        .move_mouse(x.round() as i32, y.round() as i32, true)?;
                } else {
                    let coord_space = resolve_batch_space(
                        space.as_deref(),
                        *monitor_id,
                        *window_id,
                        app.as_deref(),
                        last_screenshot,
                    )?;
                    self.input.move_mouse_in_space(*x, *y, coord_space)?;
                }
            }
            BatchStep::Click {
                x,
                y,
                button,
                action,
                count,
                space,
                monitor_id,
                window_id,
                app,
            } => {
                let btn = parse_batch_button(button.as_deref())?;
                let dir = parse_batch_direction(action.as_deref())?;
                let count = count.unwrap_or(1);
                if x.is_some() || y.is_some() {
                    let (Some(x), Some(y)) = (*x, *y) else {
                        return Err(Error::InvalidArgument(
                            "batch click step requires both x and y together".into(),
                        ));
                    };
                    let coord_space = resolve_batch_space(
                        space.as_deref(),
                        *monitor_id,
                        *window_id,
                        app.as_deref(),
                        last_screenshot,
                    )?;
                    self.input.move_mouse_in_space(x, y, coord_space)?;
                }
                match dir {
                    KeyDirection::Click => self.input.click(btn, count)?,
                    KeyDirection::Press | KeyDirection::Release => {
                        self.input.mouse_button(btn, dir)?;
                    }
                }
            }
            BatchStep::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                steps,
                space,
                monitor_id,
                window_id,
                app,
            } => {
                let btn = parse_batch_button(button.as_deref())?;
                let coord_space = resolve_batch_space(
                    space.as_deref(),
                    *monitor_id,
                    *window_id,
                    app.as_deref(),
                    last_screenshot,
                )?;
                let from = resolve_coords(*from_x, *from_y, coord_space)?;
                let to = resolve_coords(*to_x, *to_y, coord_space)?;
                self.input.drag(from, to, btn, steps.unwrap_or(15))?;
            }
            BatchStep::Scroll {
                dx,
                dy,
                smooth,
                x,
                y,
                space,
                monitor_id,
                window_id,
                app,
            } => {
                if x.is_some() || y.is_some() {
                    let (Some(x), Some(y)) = (*x, *y) else {
                        return Err(Error::InvalidArgument(
                            "batch scroll step requires both x and y together".into(),
                        ));
                    };
                    let coord_space = resolve_batch_space(
                        space.as_deref(),
                        *monitor_id,
                        *window_id,
                        app.as_deref(),
                        last_screenshot,
                    )?;
                    self.input.move_mouse_in_space(x, y, coord_space)?;
                }
                self.input.scroll(*dx, *dy, *smooth)?;
            }
            BatchStep::Type { text } => {
                self.input.type_text(text)?;
            }
            BatchStep::Key { key, direction } => {
                let dir = parse_batch_direction(direction.as_deref())?;
                self.input.key(key, dir)?;
            }
            BatchStep::Hotkey { keys } => {
                let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
                self.input.hotkey(&refs)?;
            }
            BatchStep::Wait { ms } => {
                thread::sleep(Duration::from_millis((*ms).min(10_000)));
            }
        }
        Ok(())
    }
}

fn parse_batch_button(button: Option<&str>) -> Result<MouseButton> {
    match button.unwrap_or("left").to_ascii_lowercase().as_str() {
        "left" | "l" => Ok(MouseButton::Left),
        "right" | "r" => Ok(MouseButton::Right),
        "middle" | "m" => Ok(MouseButton::Middle),
        "back" => Ok(MouseButton::Back),
        "forward" => Ok(MouseButton::Forward),
        other => Err(Error::InvalidArgument(format!(
            "invalid mouse button '{other}'"
        ))),
    }
}

fn parse_batch_direction(direction: Option<&str>) -> Result<KeyDirection> {
    match direction.unwrap_or("click").to_ascii_lowercase().as_str() {
        "click" | "tap" => Ok(KeyDirection::Click),
        "press" | "down" => Ok(KeyDirection::Press),
        "release" | "up" => Ok(KeyDirection::Release),
        other => Err(Error::InvalidArgument(format!(
            "invalid direction '{other}'"
        ))),
    }
}

fn resolve_batch_space(
    space: Option<&str>,
    monitor_id: Option<u32>,
    window_id: Option<u32>,
    app: Option<&str>,
    last_screenshot: Option<(Rect, u32, u32)>,
) -> Result<CoordSpace> {
    match space.map(str::to_ascii_lowercase).as_deref() {
        Some("last_screenshot" | "last-screenshot" | "screenshot") => {
            let (source_bounds, image_width, image_height) = last_screenshot.ok_or_else(|| {
                Error::InvalidArgument(
                    "no previous screenshot recorded for space='last_screenshot'".into(),
                )
            })?;
            return Ok(CoordSpace::Screenshot {
                source_bounds,
                image_width,
                image_height,
            });
        }
        Some("monitor") => {
            let id = monitor_id.ok_or_else(|| {
                Error::InvalidArgument("monitor_id is required when space='monitor'".into())
            })?;
            return Ok(CoordSpace::Monitor { id });
        }
        Some("window") => {
            let id = if let Some(id) = window_id {
                id
            } else if let Some(q) = app {
                screen::find_window(q)?.id
            } else {
                return Err(Error::InvalidArgument(
                    "window_id or app is required when space='window'".into(),
                ));
            };
            return Ok(CoordSpace::Window { id });
        }
        Some("global" | "desktop") => return Ok(CoordSpace::Global),
        Some(other) => {
            return Err(Error::InvalidArgument(format!("invalid space '{other}'")));
        }
        None => {}
    }

    if let Some(id) = monitor_id {
        return Ok(CoordSpace::Monitor { id });
    }
    if let Some(id) = window_id {
        return Ok(CoordSpace::Window { id });
    }
    if let Some(q) = app {
        return Ok(CoordSpace::Window {
            id: screen::find_window(q)?.id,
        });
    }
    Ok(CoordSpace::Global)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_batch_steps_json() {
        let json = r#"[
            {"op": "focus", "app": "Apple Music"},
            {"op": "click", "x": 110, "y": 62, "space": "last_screenshot"},
            {"op": "hotkey", "keys": ["ctrl", "a"]},
            {"op": "type", "text": "PUP"},
            {"op": "key", "key": "enter"},
            {"op": "wait", "ms": 100}
        ]"#;
        let steps: Vec<BatchStep> = serde_json::from_str(json).unwrap();
        assert_eq!(steps.len(), 6);
        assert!(matches!(steps[0], BatchStep::Focus { .. }));
        assert!(matches!(steps[3], BatchStep::Type { ref text } if text == "PUP"));
    }
}
