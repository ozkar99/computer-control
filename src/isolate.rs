//! Temporary physical input isolation for focus-switching bursts.
//!
//! On Windows, installs lightweight user-mode low-level hooks
//! (`WH_KEYBOARD_LL` and `WH_MOUSE_LL`) on a dedicated message-pump thread for
//! the duration of an automated burst:
//!
//! - Synthetic events injected by `computer-control` (`LLKHF_INJECTED` /
//!   `LLMHF_INJECTED`) pass through untouched.
//! - Physical key-up / mouse-button-up events pass through so any key or button
//!   the user was already holding (e.g. `WASD` in a game) never gets stuck.
//! - Physical key-down / mouse-move / mouse-button-down / wheel events are
//!   swallowed so user input never bleeds into the temporarily focused target
//!   window.
//! - Hooks are unconditionally removed on [`Drop`] (and guarded by a safety
//!   timer cap so physical input can never remain blocked indefinitely).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::Result;

/// Default safety timeout for physical input isolation (2 seconds).
pub const DEFAULT_ISOLATION_MS: u64 = 2_000;

/// Hard upper bound on physical input isolation duration (5 seconds) so the
/// user can never be locked out of their keyboard or mouse indefinitely.
pub const MAX_ISOLATION_MS: u64 = 5_000;

/// Statistics captured while [`InputIsolationGuard`] was active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IsolationStats {
    pub blocked_key_events: u64,
    pub blocked_mouse_events: u64,
}

/// RAII guard that suppresses physical keyboard and/or mouse input while
/// allowing synthetic (`SendInput`) events through.
pub struct InputIsolationGuard {
    #[cfg(target_os = "windows")]
    inner: Option<win_iso::HookThread>,
}

impl InputIsolationGuard {
    /// Starts blocking physical keyboard and/or mouse input until the returned
    /// guard is dropped (or `max_duration_ms` elapses as a safety fallback).
    pub fn start(block_keyboard: bool, block_mouse: bool, max_duration_ms: u64) -> Result<Self> {
        if !block_keyboard && !block_mouse {
            return Ok(Self {
                #[cfg(target_os = "windows")]
                inner: None,
            });
        }

        #[cfg(target_os = "windows")]
        {
            let clamped = max_duration_ms.clamp(250, MAX_ISOLATION_MS);
            let inner = win_iso::HookThread::start(block_keyboard, block_mouse, clamped)?;
            Ok(Self { inner: Some(inner) })
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = max_duration_ms;
            Ok(Self {})
        }
    }

    /// Returns the number of physical keyboard and mouse events swallowed while
    /// this guard has been active.
    #[must_use]
    pub fn stats(&self) -> IsolationStats {
        #[cfg(target_os = "windows")]
        {
            self.inner
                .as_ref()
                .map_or_else(IsolationStats::default, win_iso::HookThread::current_stats)
        }
        #[cfg(not(target_os = "windows"))]
        {
            IsolationStats::default()
        }
    }

    /// Stops input isolation immediately and returns final statistics.
    pub fn stop(mut self) -> IsolationStats {
        let stats = self.stats();
        #[cfg(target_os = "windows")]
        if let Some(inner) = self.inner.take() {
            inner.stop();
        }
        stats
    }
}

impl Drop for InputIsolationGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(inner) = self.inner.take() {
            inner.stop();
        }
    }
}

#[cfg(target_os = "windows")]
mod win_iso {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, KillTimer, LLKHF_INJECTED, MSG,
        MSLLHOOKSTRUCT, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYUP, WM_LBUTTONUP, WM_MBUTTONUP, WM_QUIT, WM_RBUTTONUP,
        WM_SYSKEYUP, WM_TIMER, WM_XBUTTONUP,
    };

    use super::IsolationStats;
    use crate::{Error, Result};

    const LLMHF_INJECTED: u32 = 0x0000_0001;
    const LLMHF_LOWER_IL_INJECTED: u32 = 0x0000_0002;

    static HOOK_LOCK: Mutex<()> = Mutex::new(());
    static BLOCK_KB: AtomicBool = AtomicBool::new(false);
    static BLOCK_MOUSE: AtomicBool = AtomicBool::new(false);
    static BLOCKED_KB_COUNT: AtomicU64 = AtomicU64::new(0);
    static BLOCKED_MOUSE_COUNT: AtomicU64 = AtomicU64::new(0);

    unsafe extern "system" fn kb_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && BLOCK_KB.load(Ordering::Relaxed) {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = (info.flags.0 & LLKHF_INJECTED.0) != 0;
            let msg = wparam.0 as u32;
            let is_key_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            // Allow synthetic events from SendInput and physical key-ups (so
            // keys held by the user prior to the burst never get stuck).
            if !injected && !is_key_up {
                BLOCKED_KB_COUNT.fetch_add(1, Ordering::Relaxed);
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    unsafe extern "system" fn mouse_hook_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && BLOCK_MOUSE.load(Ordering::Relaxed) {
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let injected = (info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0;
            let msg = wparam.0 as u32;
            let is_button_up = matches!(
                msg,
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP
            );
            if !injected && !is_button_up {
                BLOCKED_MOUSE_COUNT.fetch_add(1, Ordering::Relaxed);
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub(super) struct HookThread {
        thread_id: u32,
        handle: Option<JoinHandle<()>>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl HookThread {
        pub(super) fn start(
            block_keyboard: bool,
            block_mouse: bool,
            max_duration_ms: u64,
        ) -> Result<Self> {
            let lock = HOOK_LOCK
                .lock()
                .map_err(|_| Error::Platform("input isolation lock poisoned".into()))?;

            BLOCKED_KB_COUNT.store(0, Ordering::Relaxed);
            BLOCKED_MOUSE_COUNT.store(0, Ordering::Relaxed);
            BLOCK_KB.store(block_keyboard, Ordering::Release);
            BLOCK_MOUSE.store(block_mouse, Ordering::Release);

            let (tx, rx) = mpsc::sync_channel::<Result<u32>>(1);

            let handle = thread::Builder::new()
                .name("cc-input-isolation".into())
                .spawn(move || {
                    let tid = unsafe { GetCurrentThreadId() };
                    let mut kb_hook: Option<HHOOK> = None;
                    let mut mouse_hook: Option<HHOOK> = None;

                    let init_res: Result<()> = (|| {
                        if block_keyboard {
                            let h = unsafe {
                                SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), None, 0)
                            }
                            .map_err(|e| {
                                Error::Platform(format!(
                                    "SetWindowsHookExW(WH_KEYBOARD_LL) failed: {e}"
                                ))
                            })?;
                            kb_hook = Some(h);
                        }
                        if block_mouse {
                            let h = unsafe {
                                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0)
                            }
                            .map_err(|e| {
                                Error::Platform(format!(
                                    "SetWindowsHookExW(WH_MOUSE_LL) failed: {e}"
                                ))
                            })?;
                            mouse_hook = Some(h);
                        }
                        Ok(())
                    })();

                    if let Err(err) = init_res {
                        if let Some(h) = mouse_hook {
                            let _ = unsafe { UnhookWindowsHookEx(h) };
                        }
                        if let Some(h) = kb_hook {
                            let _ = unsafe { UnhookWindowsHookEx(h) };
                        }
                        let _ = tx.send(Err(err));
                        return;
                    }

                    // Safety timeout timer guarantees physical input can never
                    // stay blocked if the caller stalls unexpectedly.
                    let timer_id = unsafe { SetTimer(None, 0, max_duration_ms as u32, None) };
                    let _ = tx.send(Ok(tid));

                    let mut msg = MSG::default();
                    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                        if msg.message == WM_TIMER && timer_id != 0 && msg.wParam.0 == timer_id {
                            break;
                        }
                    }

                    BLOCK_KB.store(false, Ordering::Release);
                    BLOCK_MOUSE.store(false, Ordering::Release);
                    if timer_id != 0 {
                        let _ = unsafe { KillTimer(None, timer_id) };
                    }
                    if let Some(h) = mouse_hook {
                        let _ = unsafe { UnhookWindowsHookEx(h) };
                    }
                    if let Some(h) = kb_hook {
                        let _ = unsafe { UnhookWindowsHookEx(h) };
                    }
                })
                .map_err(|e| Error::Platform(format!("failed to spawn hook thread: {e}")))?;

            let thread_id = rx.recv().map_err(|_| {
                Error::Platform("input isolation thread exited before ready".into())
            })??;

            Ok(Self {
                thread_id,
                handle: Some(handle),
                _lock: lock,
            })
        }

        pub(super) fn current_stats(&self) -> IsolationStats {
            IsolationStats {
                blocked_key_events: BLOCKED_KB_COUNT.load(Ordering::Relaxed),
                blocked_mouse_events: BLOCKED_MOUSE_COUNT.load(Ordering::Relaxed),
            }
        }

        pub(super) fn stop(mut self) {
            BLOCK_KB.store(false, Ordering::Release);
            BLOCK_MOUSE.store(false, Ordering::Release);
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Keeps unused atomic imports from warning on non-Windows targets.
#[allow(dead_code)]
fn _keep_atomics(_: &AtomicU64) -> u64 {
    AtomicU64::new(0).load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_guard_starts_and_stops_cleanly() {
        let guard = InputIsolationGuard::start(false, false, 1000).unwrap();
        let stats = guard.stop();
        assert_eq!(stats, IsolationStats::default());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_isolation_guard_installs_and_unhooks_cleanly() {
        let guard = InputIsolationGuard::start(true, true, 500).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _stats = guard.stop();
    }
}
