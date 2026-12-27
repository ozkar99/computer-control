use crate::{
    BackgroundInputResult, CaptureTarget, CoordSpace, CursorPosition, InputController,
    KeyDirection, MonitorInfo, MouseButton, Rect, Result, Screenshot, ScreenshotOptions,
    WindowInfo, background, screen,
};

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
}
