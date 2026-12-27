//! Window-targeted background input that sends events directly to a window's
//! message queue without moving the physical cursor or stealing foreground
//! focus from the active application (such as a fullscreen game).
//!
//! Currently implemented on Windows via `PostMessageW` (with child-HWND
//! hit-testing, per-monitor DPI awareness, and `GetGUIThreadInfo` / child
//! control resolution).

use serde::{Deserialize, Serialize};

use crate::{CoordSpace, Error, KeyDirection, MouseButton, Result, resolve_coords};

/// Metadata returned after posting a background input event to a window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundInputResult {
    /// Top-level window ID targeted.
    pub window_id: u32,
    /// Actual window handle (top-level or deepest child control) that received
    /// the posted message(s).
    pub target_hwnd: u64,
    /// Client-area X coordinate on `target_hwnd` (for positioned mouse events).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_x: Option<i32>,
    /// Client-area Y coordinate on `target_hwnd` (for positioned mouse events).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_y: Option<i32>,
    /// Delivery mechanism identifier (e.g. `"win32:post_message"`).
    pub mechanism: String,
    /// True if the system foreground window remained unchanged across this call.
    pub focus_preserved: bool,
}

/// Posts a background `WM_MOUSEMOVE` to `window_id` at `(x, y)` in `space`
/// without moving the physical cursor or changing foreground focus.
pub fn move_mouse(
    window_id: u32,
    x: f64,
    y: f64,
    space: CoordSpace,
) -> Result<BackgroundInputResult> {
    let (gx, gy) = resolve_coords(x, y, space)?;
    #[cfg(target_os = "windows")]
    {
        win_bg::move_mouse(window_id, gx, gy)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, gx, gy);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts a background mouse click, press, or release to `window_id` at
/// `(x, y)` in `space` without moving the physical cursor or stealing focus.
pub fn click(
    window_id: u32,
    x: f64,
    y: f64,
    space: CoordSpace,
    button: MouseButton,
    direction: KeyDirection,
    count: u8,
) -> Result<BackgroundInputResult> {
    let (gx, gy) = resolve_coords(x, y, space)?;
    #[cfg(target_os = "windows")]
    {
        win_bg::click(window_id, gx, gy, button, direction, count)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, gx, gy, button, direction, count);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts a smooth background mouse drag from `from` to `to` (resolved in
/// `space`) directly to `window_id` without moving the real cursor or stealing
/// focus.
pub fn drag(
    window_id: u32,
    from: (f64, f64),
    to: (f64, f64),
    space: CoordSpace,
    button: MouseButton,
    steps: u32,
) -> Result<BackgroundInputResult> {
    let from_g = resolve_coords(from.0, from.1, space)?;
    let to_g = resolve_coords(to.0, to.1, space)?;
    #[cfg(target_os = "windows")]
    {
        win_bg::drag(window_id, from_g, to_g, button, steps)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, from_g, to_g, button, steps);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts background vertical (`delta_y`, positive = down) and/or horizontal
/// (`delta_x`, positive = right) mouse wheel events to `window_id`. If
/// `position` is omitted, scrolls at the center of the target window.
pub fn scroll(
    window_id: u32,
    position: Option<(f64, f64, CoordSpace)>,
    delta_x: i32,
    delta_y: i32,
) -> Result<BackgroundInputResult> {
    let global_pos = match position {
        Some((x, y, space)) => Some(resolve_coords(x, y, space)?),
        None => None,
    };
    #[cfg(target_os = "windows")]
    {
        win_bg::scroll(window_id, global_pos, delta_x, delta_y)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, global_pos, delta_x, delta_y);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts Unicode text directly to `window_id` (or its active editable child
/// control) via `WM_CHAR` / `WM_KEYDOWN` without stealing foreground focus.
pub fn type_text(window_id: u32, text: &str) -> Result<BackgroundInputResult> {
    #[cfg(target_os = "windows")]
    {
        win_bg::type_text(window_id, text)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, text);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts a single named key event (`click`, `press`, or `release`) directly to
/// `window_id` without stealing foreground focus.
pub fn key(
    window_id: u32,
    key_name: &str,
    direction: KeyDirection,
) -> Result<BackgroundInputResult> {
    let parsed = crate::keys::parse_key(key_name)?;
    #[cfg(target_os = "windows")]
    {
        win_bg::key(window_id, parsed, direction)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, parsed, direction);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

/// Posts a key combination (e.g. `&["ctrl", "a"]`) directly to `window_id`
/// without stealing foreground focus.
///
/// Note: applications that query hardware modifier state via
/// `GetAsyncKeyState` may ignore background modifier combos.
pub fn hotkey(window_id: u32, keys: &[&str]) -> Result<BackgroundInputResult> {
    if keys.is_empty() {
        return Err(Error::InvalidArgument(
            "hotkey requires at least one key".into(),
        ));
    }
    let parsed: Vec<enigo::Key> = keys
        .iter()
        .map(|k| crate::keys::parse_key(k))
        .collect::<Result<Vec<_>>>()?;

    #[cfg(target_os = "windows")]
    {
        win_bg::hotkey(window_id, &parsed)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window_id, parsed);
        Err(Error::Unsupported(
            "background window input is currently only implemented on Windows",
        ))
    }
}

#[cfg(target_os = "windows")]
mod win_bg {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::thread;
    use std::time::Duration;

    use enigo::Key;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
        SetThreadDpiAwarenessContext,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10,
        VK_F11, VK_F12, VK_F13, VK_F14, VK_F15, VK_F16, VK_F17, VK_F18, VK_F19, VK_F20, VK_HOME,
        VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MEDIA_NEXT_TRACK,
        VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MENU, VK_NEXT, VK_NUMLOCK, VK_PAUSE, VK_PRIOR,
        VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RSHIFT, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB,
        VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP, VkKeyScanW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CWP_SKIPDISABLED, CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, ChildWindowFromPointEx,
        EnumChildWindows, GUITHREADINFO, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow,
        GetGUIThreadInfo, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsChild,
        IsWindow, IsWindowVisible, PostMessageW, SetWindowLongPtrW, WHEEL_DELTA, WM_CHAR,
        WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK,
        WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN,
        WM_XBUTTONUP, WS_EX_NOACTIVATE, XBUTTON1, XBUTTON2,
    };
    use windows::core::BOOL;

    use super::BackgroundInputResult;
    use crate::{Error, KeyDirection, MouseButton, Result};

    const MECHANISM: &str = "win32:post_message";
    const MK_LBUTTON: u16 = 0x0001;
    const MK_RBUTTON: u16 = 0x0002;
    const MK_MBUTTON: u16 = 0x0010;
    const MK_XBUTTON1: u16 = 0x0020;
    const MK_XBUTTON2: u16 = 0x0040;

    /// Temporarily sets `WS_EX_NOACTIVATE` on a background target window so
    /// posted mouse/keyboard messages cannot activate it or steal focus from
    /// the user's active window/game, restoring the original style on drop.
    struct NoActivateGuard {
        hwnd: HWND,
        original_ex_style: Option<isize>,
    }

    impl NoActivateGuard {
        fn acquire(hwnd: HWND, current_fg: HWND) -> Self {
            if hwnd == current_fg {
                return Self {
                    hwnd,
                    original_ex_style: None,
                };
            }
            let prev = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            let flag = WS_EX_NOACTIVATE.0 as isize;
            if prev != 0 && (prev & flag) == 0 {
                let _ = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, prev | flag) };
                Self {
                    hwnd,
                    original_ex_style: Some(prev),
                }
            } else {
                Self {
                    hwnd,
                    original_ex_style: None,
                }
            }
        }
    }

    impl Drop for NoActivateGuard {
        fn drop(&mut self) {
            if let Some(prev) = self.original_ex_style.take() {
                // Brief settle so the target window's message loop drains
                // posted input while WS_EX_NOACTIVATE is still in effect.
                thread::sleep(Duration::from_millis(25));
                let _ = unsafe { SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, prev) };
            }
        }
    }

    struct DpiGuard {
        previous: Option<DPI_AWARENESS_CONTEXT>,
    }

    impl DpiGuard {
        fn per_monitor() -> Self {
            let prev =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE) };
            Self {
                previous: (!prev.0.is_null()).then_some(prev),
            }
        }
    }

    impl Drop for DpiGuard {
        fn drop(&mut self) {
            if let Some(prev) = self.previous.take() {
                unsafe {
                    SetThreadDpiAwarenessContext(prev);
                }
            }
        }
    }

    #[inline]
    pub(super) fn make_lparam(x: i32, y: i32) -> LPARAM {
        let low = (x as i16 as u16) as usize;
        let high = (y as i16 as u16) as usize;
        LPARAM(((high << 16) | low) as isize)
    }

    #[inline]
    pub(super) fn make_wheel_wparam(delta: i16, key_state: u16) -> WPARAM {
        let high = (delta as u16) as usize;
        let low = key_state as usize;
        WPARAM((high << 16) | low)
    }

    #[inline]
    fn make_xbutton_wparam(xbutton: u16, key_state: u16) -> WPARAM {
        WPARAM(((xbutton as usize) << 16) | (key_state as usize))
    }

    fn validate_hwnd(window_id: u32) -> Result<HWND> {
        let hwnd = HWND(window_id as usize as *mut c_void);
        if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(Error::WindowNotFound(format!("window id {window_id}")));
        }
        Ok(hwnd)
    }

    fn post(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Result<()> {
        unsafe { PostMessageW(Some(hwnd), msg, wparam, lparam) }
            .map_err(|e| Error::Platform(format!("PostMessageW(0x{msg:04X}) failed: {e}")))
    }

    /// Walks child HWNDs inside `top_hwnd` to find the deepest visible enabled
    /// child control at global desktop point `(gx, gy)`, returning that HWND
    /// and the point translated into its client coordinates.
    fn resolve_mouse_target(top_hwnd: HWND, gx: i32, gy: i32) -> Result<(HWND, POINT)> {
        let mut current = top_hwnd;
        let mut client_pt = POINT { x: gx, y: gy };
        if !unsafe { ScreenToClient(current, &mut client_pt) }.as_bool() {
            return Err(Error::Platform(
                "ScreenToClient failed for target window".into(),
            ));
        }

        for _ in 0..16 {
            let child = unsafe {
                ChildWindowFromPointEx(
                    current,
                    client_pt,
                    CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT,
                )
            };
            if child.0.is_null() || child == current {
                break;
            }
            let mut next_pt = POINT { x: gx, y: gy };
            if !unsafe { ScreenToClient(child, &mut next_pt) }.as_bool() {
                break;
            }
            current = child;
            client_pt = next_pt;
        }

        Ok((current, client_pt))
    }

    fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn child_input_priority(class: &str) -> u8 {
        match class {
            "Chrome_RenderWidgetHostHWND" => 100,
            "RichEditD2DPT" | "RICHEDIT50W" | "RichEdit20W" | "Edit" => 95,
            "Scintilla" | "MozillaWindowClass" => 90,
            "InputSiteWindowClass" | "Windows.UI.Input.InputSite.WindowClass" => 85,
            _ => 0,
        }
    }

    /// Resolves the best child HWND inside `top_hwnd` to receive posted
    /// keyboard messages without changing foreground focus.
    fn resolve_keyboard_target(top_hwnd: HWND) -> HWND {
        // 1. If the target window's UI thread currently records a focused child
        //    control belonging to `top_hwnd`, prefer it.
        let thread_id = unsafe { GetWindowThreadProcessId(top_hwnd, None) };
        if thread_id != 0 {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetGUIThreadInfo(thread_id, &mut info) }.is_ok()
                && !info.hwndFocus.0.is_null()
                && (info.hwndFocus == top_hwnd
                    || unsafe { IsChild(top_hwnd, info.hwndFocus) }.as_bool())
            {
                return info.hwndFocus;
            }
        }

        // 2. Otherwise search child windows for known editable/render surface
        //    classes (Notepad RichEdit/Edit, Chromium RenderWidgetHost, Firefox,
        //    Scintilla, WinUI 3 hidden InputSiteWindowClass).
        struct SearchState {
            best_hwnd: Option<HWND>,
            best_score: u8,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let state = unsafe { &mut *(lparam.0 as *mut SearchState) };
            let class = class_name(hwnd);
            let is_winui_input_site = class == "InputSiteWindowClass"
                || class == "Windows.UI.Input.InputSite.WindowClass";
            if is_winui_input_site || unsafe { IsWindowVisible(hwnd) }.as_bool() {
                let score = child_input_priority(&class);
                if score > state.best_score {
                    state.best_score = score;
                    state.best_hwnd = Some(hwnd);
                }
            }
            BOOL(1)
        }

        let mut state = SearchState {
            best_hwnd: None,
            best_score: 0,
        };
        let _ = unsafe {
            EnumChildWindows(
                Some(top_hwnd),
                Some(enum_proc),
                LPARAM(&raw mut state as isize),
            )
        };

        state.best_hwnd.unwrap_or(top_hwnd)
    }

    fn mouse_messages(button: MouseButton) -> (u32, u32, u32, WPARAM, WPARAM) {
        match button {
            MouseButton::Left => (
                WM_LBUTTONDOWN,
                WM_LBUTTONUP,
                WM_LBUTTONDBLCLK,
                WPARAM(MK_LBUTTON as usize),
                WPARAM(0),
            ),
            MouseButton::Right => (
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_RBUTTONDBLCLK,
                WPARAM(MK_RBUTTON as usize),
                WPARAM(0),
            ),
            MouseButton::Middle => (
                WM_MBUTTONDOWN,
                WM_MBUTTONUP,
                WM_MBUTTONDBLCLK,
                WPARAM(MK_MBUTTON as usize),
                WPARAM(0),
            ),
            MouseButton::Back => (
                WM_XBUTTONDOWN,
                WM_XBUTTONUP,
                WM_XBUTTONDBLCLK,
                make_xbutton_wparam(XBUTTON1, MK_XBUTTON1),
                make_xbutton_wparam(XBUTTON1, 0),
            ),
            MouseButton::Forward => (
                WM_XBUTTONDOWN,
                WM_XBUTTONUP,
                WM_XBUTTONDBLCLK,
                make_xbutton_wparam(XBUTTON2, MK_XBUTTON2),
                make_xbutton_wparam(XBUTTON2, 0),
            ),
        }
    }

    pub(super) fn move_mouse(window_id: u32, gx: i32, gy: i32) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let (target, pt) = resolve_mouse_target(top_hwnd, gx, gy)?;
        post(target, WM_MOUSEMOVE, WPARAM(0), make_lparam(pt.x, pt.y))?;
        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: Some(pt.x),
            client_y: Some(pt.y),
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    pub(super) fn click(
        window_id: u32,
        gx: i32,
        gy: i32,
        button: MouseButton,
        direction: KeyDirection,
        count: u8,
    ) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let _no_activate = NoActivateGuard::acquire(top_hwnd, fg_before);
        let (target, pt) = resolve_mouse_target(top_hwnd, gx, gy)?;
        let lparam = make_lparam(pt.x, pt.y);
        let (down_msg, up_msg, dbl_msg, down_wparam, up_wparam) = mouse_messages(button);

        post(target, WM_MOUSEMOVE, WPARAM(0), lparam)?;

        match direction {
            KeyDirection::Press => {
                post(target, down_msg, down_wparam, lparam)?;
            }
            KeyDirection::Release => {
                post(target, up_msg, up_wparam, lparam)?;
            }
            KeyDirection::Click => {
                let count = count.clamp(1, 10);
                for i in 0..count {
                    if i > 0 {
                        thread::sleep(Duration::from_millis(25));
                    }
                    let msg = if i % 2 == 1 { dbl_msg } else { down_msg };
                    post(target, msg, down_wparam, lparam)?;
                    thread::sleep(Duration::from_millis(15));
                    post(target, up_msg, up_wparam, lparam)?;
                }
            }
        }

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: Some(pt.x),
            client_y: Some(pt.y),
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    pub(super) fn drag(
        window_id: u32,
        from: (i32, i32),
        to: (i32, i32),
        button: MouseButton,
        steps: u32,
    ) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let _no_activate = NoActivateGuard::acquire(top_hwnd, fg_before);
        let steps = steps.clamp(1, 200);
        let (target, start_pt) = resolve_mouse_target(top_hwnd, from.0, from.1)?;
        let (down_msg, up_msg, _, down_wparam, up_wparam) = mouse_messages(button);

        post(
            target,
            WM_MOUSEMOVE,
            WPARAM(0),
            make_lparam(start_pt.x, start_pt.y),
        )?;
        post(
            target,
            down_msg,
            down_wparam,
            make_lparam(start_pt.x, start_pt.y),
        )?;

        let mut end_pt = start_pt;
        for step in 1..=steps {
            let t = f64::from(step) / f64::from(steps);
            let gx = (f64::from(from.0) + (f64::from(to.0) - f64::from(from.0)) * t).round() as i32;
            let gy = (f64::from(from.1) + (f64::from(to.1) - f64::from(from.1)) * t).round() as i32;
            let mut pt = POINT { x: gx, y: gy };
            if unsafe { ScreenToClient(target, &mut pt) }.as_bool() {
                end_pt = pt;
            }
            post(target, WM_MOUSEMOVE, down_wparam, make_lparam(pt.x, pt.y))?;
            thread::sleep(Duration::from_millis(5));
        }

        post(target, up_msg, up_wparam, make_lparam(end_pt.x, end_pt.y))?;

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: Some(end_pt.x),
            client_y: Some(end_pt.y),
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    pub(super) fn scroll(
        window_id: u32,
        global_pos: Option<(i32, i32)>,
        delta_x: i32,
        delta_y: i32,
    ) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;

        let (gx, gy) = match global_pos {
            Some(p) => p,
            None => {
                let mut rect = RECT::default();
                unsafe { GetWindowRect(top_hwnd, &mut rect) }
                    .map_err(|e| Error::Platform(format!("GetWindowRect failed: {e}")))?;
                ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2)
            }
        };

        let (target, client_pt) = resolve_mouse_target(top_hwnd, gx, gy)?;
        // WM_MOUSEWHEEL / WM_MOUSEHWHEEL carry *screen* coordinates in lParam.
        let screen_lparam = make_lparam(gx, gy);

        if delta_y != 0 {
            // Positive delta_y means scroll down; Win32 WM_MOUSEWHEEL uses
            // negative WHEEL_DELTA for scrolling down.
            let raw = delta_y
                .saturating_neg()
                .saturating_mul(WHEEL_DELTA as i32)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            post(
                target,
                WM_MOUSEWHEEL,
                make_wheel_wparam(raw, 0),
                screen_lparam,
            )?;
        }
        if delta_x != 0 {
            let raw = delta_x
                .saturating_mul(WHEEL_DELTA as i32)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            post(
                target,
                WM_MOUSEHWHEEL,
                make_wheel_wparam(raw, 0),
                screen_lparam,
            )?;
        }

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: Some(client_pt.x),
            client_y: Some(client_pt.y),
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    fn key_lparam(vk: u16, is_up: bool, is_extended: bool) -> LPARAM {
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as usize;
        let mut bits: usize = 1 | ((scan & 0xFF) << 16);
        if is_extended {
            bits |= 1 << 24;
        }
        if is_up {
            bits |= (1 << 30) | (1 << 31);
        }
        LPARAM(bits as isize)
    }

    fn key_to_vk(key: Key) -> Result<(u16, bool, Option<u16>)> {
        // Returns: (virtual_key, is_extended, optional_char_code_for_wm_char)
        let res = match key {
            Key::Return => (VK_RETURN.0, false, Some(b'\r' as u16)),
            Key::Tab => (VK_TAB.0, false, Some(b'\t' as u16)),
            Key::Space => (VK_SPACE.0, false, Some(b' ' as u16)),
            Key::Backspace => (VK_BACK.0, false, None),
            Key::Delete => (VK_DELETE.0, true, None),
            Key::Escape => (VK_ESCAPE.0, false, None),
            Key::Home => (VK_HOME.0, true, None),
            Key::End => (VK_END.0, true, None),
            Key::PageUp => (VK_PRIOR.0, true, None),
            Key::PageDown => (VK_NEXT.0, true, None),
            Key::UpArrow => (VK_UP.0, true, None),
            Key::DownArrow => (VK_DOWN.0, true, None),
            Key::LeftArrow => (VK_LEFT.0, true, None),
            Key::RightArrow => (VK_RIGHT.0, true, None),
            Key::Insert => (VK_INSERT.0, true, None),
            Key::Pause => (VK_PAUSE.0, false, None),
            Key::PrintScr => (VK_SNAPSHOT.0, true, None),
            Key::CapsLock => (VK_CAPITAL.0, false, None),
            Key::Numlock => (VK_NUMLOCK.0, true, None),
            Key::Control => (VK_CONTROL.0, false, None),
            Key::LControl => (VK_LCONTROL.0, false, None),
            Key::RControl => (VK_RCONTROL.0, true, None),
            Key::Shift => (VK_SHIFT.0, false, None),
            Key::LShift => (VK_LSHIFT.0, false, None),
            Key::RShift => (VK_RSHIFT.0, false, None),
            Key::Alt => (VK_MENU.0, false, None),
            Key::Meta => (VK_LWIN.0, true, None),
            Key::F1 => (VK_F1.0, false, None),
            Key::F2 => (VK_F2.0, false, None),
            Key::F3 => (VK_F3.0, false, None),
            Key::F4 => (VK_F4.0, false, None),
            Key::F5 => (VK_F5.0, false, None),
            Key::F6 => (VK_F6.0, false, None),
            Key::F7 => (VK_F7.0, false, None),
            Key::F8 => (VK_F8.0, false, None),
            Key::F9 => (VK_F9.0, false, None),
            Key::F10 => (VK_F10.0, false, None),
            Key::F11 => (VK_F11.0, false, None),
            Key::F12 => (VK_F12.0, false, None),
            Key::F13 => (VK_F13.0, false, None),
            Key::F14 => (VK_F14.0, false, None),
            Key::F15 => (VK_F15.0, false, None),
            Key::F16 => (VK_F16.0, false, None),
            Key::F17 => (VK_F17.0, false, None),
            Key::F18 => (VK_F18.0, false, None),
            Key::F19 => (VK_F19.0, false, None),
            Key::F20 => (VK_F20.0, false, None),
            Key::VolumeUp => (VK_VOLUME_UP.0, true, None),
            Key::VolumeDown => (VK_VOLUME_DOWN.0, true, None),
            Key::VolumeMute => (VK_VOLUME_MUTE.0, true, None),
            Key::MediaPlayPause => (VK_MEDIA_PLAY_PAUSE.0, true, None),
            Key::MediaNextTrack => (VK_MEDIA_NEXT_TRACK.0, true, None),
            Key::MediaPrevTrack => (VK_MEDIA_PREV_TRACK.0, true, None),
            Key::Unicode(ch) => {
                let mut utf16 = [0u16; 2];
                let units = ch.encode_utf16(&mut utf16);
                let first = units[0];
                let scanned = unsafe { VkKeyScanW(first) };
                let vk = if scanned == -1 {
                    0
                } else {
                    (scanned as u16) & 0xFF
                };
                (vk, false, Some(first))
            }
            _ => {
                return Err(Error::InvalidKey(format!(
                    "key {key:?} is not supported for Windows background posting"
                )));
            }
        };
        let _ = VK_LMENU;
        Ok(res)
    }

    pub(super) fn type_text(window_id: u32, text: &str) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let _no_activate = NoActivateGuard::acquire(top_hwnd, fg_before);
        let target = resolve_keyboard_target(top_hwnd);

        for ch in text.chars() {
            match ch {
                '\n' | '\r' => {
                    post(
                        target,
                        WM_KEYDOWN,
                        WPARAM(VK_RETURN.0 as usize),
                        key_lparam(VK_RETURN.0, false, false),
                    )?;
                    post(
                        target,
                        WM_CHAR,
                        WPARAM(b'\r' as usize),
                        key_lparam(VK_RETURN.0, false, false),
                    )?;
                    post(
                        target,
                        WM_KEYUP,
                        WPARAM(VK_RETURN.0 as usize),
                        key_lparam(VK_RETURN.0, true, false),
                    )?;
                }
                '\t' => {
                    post(
                        target,
                        WM_KEYDOWN,
                        WPARAM(VK_TAB.0 as usize),
                        key_lparam(VK_TAB.0, false, false),
                    )?;
                    post(
                        target,
                        WM_CHAR,
                        WPARAM(b'\t' as usize),
                        key_lparam(VK_TAB.0, false, false),
                    )?;
                    post(
                        target,
                        WM_KEYUP,
                        WPARAM(VK_TAB.0 as usize),
                        key_lparam(VK_TAB.0, true, false),
                    )?;
                }
                _ => {
                    let mut buf = [0u16; 2];
                    for unit in ch.encode_utf16(&mut buf) {
                        post(target, WM_CHAR, WPARAM(*unit as usize), LPARAM(1))?;
                    }
                }
            }
        }

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: None,
            client_y: None,
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    pub(super) fn key(
        window_id: u32,
        parsed: Key,
        direction: KeyDirection,
    ) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let _no_activate = NoActivateGuard::acquire(top_hwnd, fg_before);
        let target = resolve_keyboard_target(top_hwnd);
        let (vk, ext, ch_opt) = key_to_vk(parsed)?;

        match direction {
            KeyDirection::Press => {
                if vk != 0 {
                    post(
                        target,
                        WM_KEYDOWN,
                        WPARAM(vk as usize),
                        key_lparam(vk, false, ext),
                    )?;
                }
            }
            KeyDirection::Release => {
                if vk != 0 {
                    post(
                        target,
                        WM_KEYUP,
                        WPARAM(vk as usize),
                        key_lparam(vk, true, ext),
                    )?;
                }
            }
            KeyDirection::Click => {
                if let Some(ch) = ch_opt
                    && vk == 0
                {
                    post(target, WM_CHAR, WPARAM(ch as usize), LPARAM(1))?;
                } else {
                    post(
                        target,
                        WM_KEYDOWN,
                        WPARAM(vk as usize),
                        key_lparam(vk, false, ext),
                    )?;
                    if let Some(ch) = ch_opt {
                        post(
                            target,
                            WM_CHAR,
                            WPARAM(ch as usize),
                            key_lparam(vk, false, ext),
                        )?;
                    }
                    post(
                        target,
                        WM_KEYUP,
                        WPARAM(vk as usize),
                        key_lparam(vk, true, ext),
                    )?;
                }
            }
        }

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: None,
            client_y: None,
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }

    pub(super) fn hotkey(window_id: u32, keys: &[Key]) -> Result<BackgroundInputResult> {
        let _dpi = DpiGuard::per_monitor();
        let fg_before = unsafe { GetForegroundWindow() };
        let top_hwnd = validate_hwnd(window_id)?;
        let _no_activate = NoActivateGuard::acquire(top_hwnd, fg_before);
        let target = resolve_keyboard_target(top_hwnd);

        let mapped: Vec<(u16, bool)> = keys
            .iter()
            .map(|&k| {
                let (vk, ext, _) = key_to_vk(k)?;
                if vk == 0 {
                    return Err(Error::InvalidKey(format!(
                        "key {k:?} has no virtual-key code for background hotkey"
                    )));
                }
                Ok((vk, ext))
            })
            .collect::<Result<Vec<_>>>()?;

        let (modifiers, last) = mapped.split_at(mapped.len() - 1);
        for &(vk, ext) in modifiers {
            post(
                target,
                WM_KEYDOWN,
                WPARAM(vk as usize),
                key_lparam(vk, false, ext),
            )?;
        }
        let (last_vk, last_ext) = last[0];
        post(
            target,
            WM_KEYDOWN,
            WPARAM(last_vk as usize),
            key_lparam(last_vk, false, last_ext),
        )?;
        post(
            target,
            WM_KEYUP,
            WPARAM(last_vk as usize),
            key_lparam(last_vk, true, last_ext),
        )?;
        for &(vk, ext) in modifiers.iter().rev() {
            post(
                target,
                WM_KEYUP,
                WPARAM(vk as usize),
                key_lparam(vk, true, ext),
            )?;
        }

        let focus_preserved = unsafe { GetForegroundWindow() } == fg_before;
        Ok(BackgroundInputResult {
            window_id,
            target_hwnd: target.0 as usize as u64,
            client_x: None,
            client_y: None,
            mechanism: MECHANISM.into(),
            focus_preserved,
        })
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::win_bg::{make_lparam, make_wheel_wparam};

    #[test]
    fn packs_signed_lparam_and_wheel_wparam() {
        // Positive coords
        let lp = make_lparam(100, 250);
        assert_eq!((lp.0 as usize) & 0xFFFF, 100);
        assert_eq!(((lp.0 as usize) >> 16) & 0xFFFF, 250);

        // Negative coords (two's complement i16, no sign-extension bleed)
        let lp_neg = make_lparam(-10, -20);
        assert_eq!(((lp_neg.0 as usize) & 0xFFFF) as u16 as i16, -10);
        assert_eq!((((lp_neg.0 as usize) >> 16) & 0xFFFF) as u16 as i16, -20);

        // Negative wheel delta (scroll down)
        let wp = make_wheel_wparam(-120, 0);
        assert_eq!(((wp.0 >> 16) & 0xFFFF) as u16 as i16, -120);
        assert_eq!(wp.0 & 0xFFFF, 0);
    }
}
