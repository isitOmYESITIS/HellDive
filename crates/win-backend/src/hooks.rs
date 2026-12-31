//! Low-level global keyboard/mouse hook routing (`WH_KEYBOARD_LL` /
//! `WH_MOUSE_LL`) implementing [`HookBackend`].
//!
//! Safety guarantees:
//! - Dedicated OS thread owns the Win32 message loop and unhooks on exit.
//! - `GetMessageW == -1` emits [`HookEvent::HookFailed`] so the brain stops
//!   immediately instead of running blind without `Esc×2`.
//! - Events stamped with [`HELLDIVE_EVENT_TAG`] are ignored so synthetic
//!   HellDive actions never trigger user takeover.
//! - All routing logic lives in pure [`HookRouter`] for 100% offline testing.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use helldive_protocol::traits::{BackendError, BoxFuture, HookBackend, HookEvent};

use crate::HELLDIVE_EVENT_TAG;
use crate::kill_switch::{KillSwitchDetector, PointerTolerance, PttState, TakeoverDetector};

/// Default Win32 virtual-key code for `VK_ESCAPE`.
pub const VK_ESCAPE_CODE: u32 = 0x1B;

/// Default Win32 virtual-key code for `VK_SPACE` (paired with Ctrl in app PTT).
pub const VK_SPACE_CODE: u32 = 0x20;

/// Configuration for [`HookRouter`] and [`Win32HookBackend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookConfig {
    pub ptt_vk: u32,
    pub tolerance: PointerTolerance,
}

impl Default for HookConfig {
    fn default() -> Self {
        Self {
            ptt_vk: VK_SPACE_CODE,
            tolerance: PointerTolerance::Normal,
        }
    }
}

/// Pure, offline-testable router translating raw hook events into [`HookEvent`].
#[derive(Debug)]
pub struct HookRouter {
    ptt_vk: u32,
    takeover_enabled: bool,
    kill_switch: KillSwitchDetector,
    ptt: PttState,
    takeover: TakeoverDetector,
}

impl HookRouter {
    #[must_use]
    pub const fn new(config: HookConfig) -> Self {
        Self {
            ptt_vk: config.ptt_vk,
            takeover_enabled: false,
            kill_switch: KillSwitchDetector::new(),
            ptt: PttState::new(),
            takeover: TakeoverDetector::new(config.tolerance),
        }
    }

    pub fn set_takeover_enabled(&mut self, enabled: bool) {
        self.takeover_enabled = enabled;
        self.takeover.reset();
    }

    pub fn set_tolerance(&mut self, tolerance: PointerTolerance) {
        self.takeover.set_tolerance(tolerance);
    }

    /// Processes a raw keyboard event. Returns `Some(HookEvent)` when a global
    /// transition (`Esc×2`, `PttPressed`, `PttReleased`) occurs.
    pub fn on_key(
        &mut self,
        vk_code: u32,
        is_down: bool,
        extra_info: usize,
        now_ms: u64,
    ) -> Option<HookEvent> {
        if extra_info == HELLDIVE_EVENT_TAG {
            return None;
        }
        if vk_code == VK_ESCAPE_CODE {
            if is_down {
                if self.kill_switch.on_esc_down(now_ms) {
                    return Some(HookEvent::EmergencyStop);
                }
            } else {
                self.kill_switch.on_esc_up();
            }
            return None;
        }
        if vk_code == self.ptt_vk {
            if is_down {
                if self.ptt.on_down() {
                    return Some(HookEvent::PttPressed);
                }
            } else if self.ptt.on_up() {
                return Some(HookEvent::PttReleased);
            }
        }
        None
    }

    /// Processes a raw pointer-move event when Drive-mode takeover monitoring
    /// is enabled.
    pub fn on_mouse_move(&mut self, x: i32, y: i32, extra_info: usize) -> Option<HookEvent> {
        if !self.takeover_enabled {
            return None;
        }
        if self.takeover.on_pointer_move(x, y, extra_info) {
            self.takeover_enabled = false;
            return Some(HookEvent::UserTakeover {
                reason: "pointer movement detected".to_owned(),
            });
        }
        None
    }
}

/// Shared state drained by [`Win32HookBackend`].
#[derive(Debug)]
struct SharedHookState {
    router: HookRouter,
    events: VecDeque<HookEvent>,
    stopped: bool,
}

/// Returns a plain warning when the active foreground window is elevated
/// (Windows UIPI blocks non-elevated hooks and input injection).
#[must_use]
pub const fn uipi_warning(foreground_elevated: bool) -> Option<&'static str> {
    if foreground_elevated {
        Some(
            "Active window is elevated (admin). Non-elevated Esc×2 hooks and input cannot control it until focus leaves or HellDive matches elevation.",
        )
    } else {
        None
    }
}

/// Real Windows low-level hook monitor backed by a dedicated Win32 thread.
#[cfg(windows)]
pub struct Win32HookBackend {
    shared: Arc<Mutex<SharedHookState>>,
    alive: Arc<AtomicBool>,
    thread_id: u32,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[cfg(windows)]
impl Win32HookBackend {
    /// Spawns the dedicated `WH_KEYBOARD_LL` + `WH_MOUSE_LL` hook thread.
    pub fn start(config: HookConfig) -> Result<Self, BackendError> {
        sys::start_impl(config)
    }

    /// Enables or disables pointer-movement takeover detection (Drive mode).
    pub fn set_takeover_enabled(&self, enabled: bool) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.router.set_takeover_enabled(enabled);
        }
    }

    /// Returns `true` while the dedicated low-level hook loop is actively running.
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Returns a shared liveness flag suitable for per-character Drive abort checks.
    #[must_use]
    pub fn alive_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.alive)
    }
}

#[cfg(windows)]
impl HookBackend for Win32HookBackend {
    fn poll_event(&self) -> BoxFuture<'_, Result<Option<HookEvent>, BackendError>> {
        let result = self
            .shared
            .lock()
            .map(|mut g| g.events.pop_front())
            .map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "win32 hook state lock poisoned".to_owned(),
            });
        Box::pin(async move { result })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), BackendError>> {
        sys::stop_impl(&self.shared, &self.alive, self.thread_id, &self.join);
        Box::pin(async { Ok(()) })
    }
}

#[cfg(windows)]
impl Drop for Win32HookBackend {
    fn drop(&mut self) {
        sys::stop_impl(&self.shared, &self.alive, self.thread_id, &self.join);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock, mpsc};
    use std::thread::{self, JoinHandle};
    use std::time::Instant;

    use helldive_protocol::traits::{BackendError, HookEvent};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW,
        SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
        WM_MOUSEMOVE, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    use super::{HookConfig, HookRouter, SharedHookState, Win32HookBackend};

    struct GlobalHookCtx {
        shared: Arc<Mutex<SharedHookState>>,
        origin: Instant,
    }

    static HOOK_CTX: OnceLock<Mutex<Option<GlobalHookCtx>>> = OnceLock::new();

    fn ctx_slot() -> &'static Mutex<Option<GlobalHookCtx>> {
        HOOK_CTX.get_or_init(|| Mutex::new(None))
    }

    fn push_event(shared: &Arc<Mutex<SharedHookState>>, ev: HookEvent) {
        if let Ok(mut guard) = shared.lock()
            && !guard.stopped
        {
            guard.events.push_back(ev);
        }
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam != 0 {
            // SAFETY: Win32 guarantees `lparam` points to `KBDLLHOOKSTRUCT` for `code >= 0`.
            let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let msg = wparam as u32;
            let is_down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
            let is_up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
            if (is_down || is_up)
                && let Ok(slot) = ctx_slot().lock()
                && let Some(ref ctx) = *slot
            {
                let now_ms = u64::try_from(ctx.origin.elapsed().as_millis()).unwrap_or(u64::MAX);
                if let Ok(mut guard) = ctx.shared.lock()
                    && !guard.stopped
                    && let Some(ev) =
                        guard
                            .router
                            .on_key(kb.vkCode, is_down, kb.dwExtraInfo, now_ms)
                {
                    guard.events.push_back(ev);
                }
            }
        }
        // SAFETY: always forwards to the next hook in the chain.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam != 0 && (wparam as u32) == WM_MOUSEMOVE {
            // SAFETY: Win32 guarantees `lparam` points to `MSLLHOOKSTRUCT` for `code >= 0`.
            let ms = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            if let Ok(slot) = ctx_slot().lock()
                && let Some(ref ctx) = *slot
                && let Ok(mut guard) = ctx.shared.lock()
                && !guard.stopped
                && let Some(ev) = guard.router.on_mouse_move(ms.pt.x, ms.pt.y, ms.dwExtraInfo)
            {
                guard.events.push_back(ev);
            }
        }
        // SAFETY: always forwards to the next hook in the chain.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    pub(super) fn start_impl(config: HookConfig) -> Result<Win32HookBackend, BackendError> {
        let shared = Arc::new(Mutex::new(SharedHookState {
            router: HookRouter::new(config),
            events: VecDeque::new(),
            stopped: false,
        }));
        let alive = Arc::new(AtomicBool::new(false));
        {
            let mut slot = ctx_slot().lock().map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "global hook context lock poisoned".to_owned(),
            })?;
            if slot.is_some() {
                return Err(BackendError {
                    code: "hook_already_running".to_owned(),
                    message: "Win32HookBackend is already active".to_owned(),
                });
            }
            *slot = Some(GlobalHookCtx {
                shared: Arc::clone(&shared),
                origin: Instant::now(),
            });
        }

        let (tx, rx) = mpsc::channel::<Result<u32, BackendError>>();
        let shared_thread = Arc::clone(&shared);
        let alive_thread = Arc::clone(&alive);
        let handle = thread::Builder::new()
            .name("helldive-ll-hooks".to_owned())
            .spawn(move || {
                // SAFETY: acquires current thread ID and module handle for low-level hooks.
                let tid = unsafe { GetCurrentThreadId() };
                let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
                let kb_hook =
                    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), inst, 0) };
                let ms_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), inst, 0) };

                if kb_hook.is_null() || ms_hook.is_null() {
                    if !kb_hook.is_null() {
                        unsafe {
                            let _ = UnhookWindowsHookEx(kb_hook);
                        }
                    }
                    if !ms_hook.is_null() {
                        unsafe {
                            let _ = UnhookWindowsHookEx(ms_hook);
                        }
                    }
                    if let Ok(mut slot) = ctx_slot().lock() {
                        *slot = None;
                    }
                    let _ = tx.send(Err(BackendError {
                        code: "hook_install_failed".to_owned(),
                        message: "SetWindowsHookExW failed to install low-level hooks".to_owned(),
                    }));
                    return;
                }

                alive_thread.store(true, Ordering::Release);
                let _ = tx.send(Ok(tid));

                let mut msg = MSG {
                    hwnd: std::ptr::null_mut(),
                    message: 0,
                    wParam: 0,
                    lParam: 0,
                    time: 0,
                    pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
                };
                loop {
                    // SAFETY: standard Win32 message pump for LL hook thread.
                    let ret = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                    if ret == 0 {
                        break;
                    }
                    if ret == -1 {
                        alive_thread.store(false, Ordering::Release);
                        push_event(
                            &shared_thread,
                            HookEvent::HookFailed {
                                message: "GetMessageW returned -1 on hook thread".to_owned(),
                            },
                        );
                        break;
                    }
                }

                alive_thread.store(false, Ordering::Release);
                // SAFETY: unhooks both handles installed on this thread.
                unsafe {
                    let _ = UnhookWindowsHookEx(kb_hook);
                    let _ = UnhookWindowsHookEx(ms_hook);
                }
                if let Ok(mut slot) = ctx_slot().lock() {
                    *slot = None;
                }
            })
            .map_err(|e| {
                if let Ok(mut slot) = ctx_slot().lock() {
                    *slot = None;
                }
                BackendError {
                    code: "hook_thread_failed".to_owned(),
                    message: format!("failed to spawn hook thread: {e}"),
                }
            })?;

        match rx.recv() {
            Ok(Ok(thread_id)) => Ok(Win32HookBackend {
                shared,
                alive,
                thread_id,
                join: Mutex::new(Some(handle)),
            }),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                if let Ok(mut slot) = ctx_slot().lock() {
                    *slot = None;
                }
                Err(BackendError {
                    code: "hook_init_dropped".to_owned(),
                    message: "hook thread exited before initialization completed".to_owned(),
                })
            }
        }
    }

    pub(super) fn stop_impl(
        shared: &Arc<Mutex<SharedHookState>>,
        alive: &Arc<AtomicBool>,
        thread_id: u32,
        join: &Mutex<Option<JoinHandle<()>>>,
    ) {
        alive.store(false, Ordering::Release);
        if let Ok(mut guard) = shared.lock() {
            guard.stopped = true;
            guard.events.clear();
        }
        if thread_id != 0 {
            // SAFETY: signals the dedicated hook thread message loop to exit cleanly.
            unsafe {
                let _ = PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
            }
        }
        if let Ok(mut slot) = join.lock()
            && let Some(handle) = slot.take()
        {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use helldive_protocol::traits::HookEvent;

    use super::{HookConfig, HookRouter, VK_ESCAPE_CODE, VK_SPACE_CODE};
    use crate::HELLDIVE_EVENT_TAG;
    use crate::kill_switch::PointerTolerance;

    #[test]
    fn router_handles_esc_double_tap_ptt_and_takeover_ignoring_tagged_events() {
        let mut r = HookRouter::new(HookConfig {
            ptt_vk: VK_SPACE_CODE,
            tolerance: PointerTolerance::Normal,
        });

        // Tagged synthetic Esc never triggers stop.
        assert_eq!(r.on_key(VK_ESCAPE_CODE, true, HELLDIVE_EVENT_TAG, 10), None);
        assert_eq!(
            r.on_key(VK_ESCAPE_CODE, false, HELLDIVE_EVENT_TAG, 20),
            None
        );

        // Real Esc×2 triggers EmergencyStop.
        assert_eq!(r.on_key(VK_ESCAPE_CODE, true, 0, 100), None);
        assert_eq!(r.on_key(VK_ESCAPE_CODE, false, 0, 150), None);
        assert_eq!(
            r.on_key(VK_ESCAPE_CODE, true, 0, 400),
            Some(HookEvent::EmergencyStop)
        );
        assert_eq!(r.on_key(VK_ESCAPE_CODE, false, 0, 450), None);

        // PTT emits rising and falling edges once each.
        assert_eq!(
            r.on_key(VK_SPACE_CODE, true, 0, 500),
            Some(HookEvent::PttPressed)
        );
        assert_eq!(r.on_key(VK_SPACE_CODE, true, 0, 600), None);
        assert_eq!(
            r.on_key(VK_SPACE_CODE, false, 0, 700),
            Some(HookEvent::PttReleased)
        );

        // Mouse takeover stays dormant until Drive mode enables it.
        assert_eq!(r.on_mouse_move(0, 0, 0), None);
        assert_eq!(r.on_mouse_move(500, 500, 0), None);

        r.set_takeover_enabled(true);
        assert_eq!(r.on_mouse_move(100, 100, 0), None);
        assert_eq!(r.on_mouse_move(900, 900, HELLDIVE_EVENT_TAG), None);
        assert!(matches!(
            r.on_mouse_move(130, 100, 0),
            Some(HookEvent::UserTakeover { .. })
        ));
        // Auto-disables after firing once.
        assert_eq!(r.on_mouse_move(300, 300, 0), None);
        assert!(super::uipi_warning(true).is_some());
        assert!(super::uipi_warning(false).is_none());
    }
}
