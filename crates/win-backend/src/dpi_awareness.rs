//! Process Per-Monitor DPI Awareness v2 initialization and live
//! `WM_DISPLAYCHANGE` monitoring via a dedicated message-only Win32 window.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Attempts to opt the current process into
/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
///
/// Safe to call once at startup; returns `true` when set or already active.
#[cfg(windows)]
#[must_use]
#[allow(unsafe_code)]
pub fn enable_per_monitor_dpi_v2() -> bool {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };

    // SAFETY: pure process-wide DPI opt-in flag taking a predefined OS constant.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 }
}

/// Non-Windows no-op.
#[cfg(not(windows))]
#[must_use]
pub const fn enable_per_monitor_dpi_v2() -> bool {
    false
}

/// Background thread owning a hidden top-level Win32 window that listens for
/// `WM_DISPLAYCHANGE` (monitor plug/unplug, resolution, or DPI scale changes).
#[cfg(windows)]
pub struct DisplayChangeWatcher {
    generation: Arc<AtomicU64>,
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl DisplayChangeWatcher {
    /// Spawns the watcher thread and invokes `on_change` whenever Windows
    /// broadcasts `WM_DISPLAYCHANGE`.
    pub fn start(
        on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, helldive_protocol::traits::BackendError> {
        sys::start_impl(on_change)
    }

    /// Monotonic counter incremented on every `WM_DISPLAYCHANGE` notification.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

#[cfg(windows)]
impl Drop for DisplayChangeWatcher {
    fn drop(&mut self) {
        sys::stop_impl(self.thread_id, &mut self.join);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::ptr;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, OnceLock, mpsc};
    use std::thread::{self, JoinHandle};

    use helldive_protocol::traits::BackendError;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
        PostThreadMessageW, RegisterClassW, TranslateMessage, WM_DISPLAYCHANGE, WM_QUIT, WNDCLASSW,
        WS_OVERLAPPED,
    };

    use super::DisplayChangeWatcher;

    struct WatcherCtx {
        generation: Arc<AtomicU64>,
        on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    static WATCHER_CTX: OnceLock<std::sync::Mutex<Option<WatcherCtx>>> = OnceLock::new();

    fn slot() -> &'static std::sync::Mutex<Option<WatcherCtx>> {
        WATCHER_CTX.get_or_init(|| std::sync::Mutex::new(None))
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_DISPLAYCHANGE
            && let Ok(guard) = slot().lock()
            && let Some(ref ctx) = *guard
        {
            ctx.generation.fetch_add(1, Ordering::AcqRel);
            if let Some(ref cb) = ctx.on_change {
                cb();
            }
        }
        // SAFETY: forwards all window messages to the default Win32 procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    pub(super) fn start_impl(
        on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<DisplayChangeWatcher, BackendError> {
        let generation = Arc::new(AtomicU64::new(0));
        if let Ok(mut guard) = slot().lock() {
            *guard = Some(WatcherCtx {
                generation: Arc::clone(&generation),
                on_change,
            });
        }
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, BackendError>>(1);

        let join = thread::Builder::new()
            .name("helldive-display-watch".to_owned())
            .spawn(move || {
                let class_name: Vec<u16> = "HellDiveDisplayWatch\0".encode_utf16().collect();
                let hinst = unsafe { GetModuleHandleW(ptr::null()) };
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinst,
                    lpszClassName: class_name.as_ptr(),
                    ..Default::default()
                };
                unsafe {
                    let _ = RegisterClassW(&wc);
                }
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        WS_OVERLAPPED,
                        0,
                        0,
                        0,
                        0,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        hinst,
                        ptr::null(),
                    )
                };
                if hwnd.is_null() {
                    let _ = ready_tx.send(Err(BackendError {
                        code: "display_watch_window_failed".to_owned(),
                        message: "CreateWindowExW failed for display-change watcher".to_owned(),
                    }));
                    return;
                }
                let tid = unsafe { GetCurrentThreadId() };
                let _ = ready_tx.send(Ok(tid));
                let mut msg = MSG::default();
                loop {
                    let ret = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
                    if ret <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        let _ = DispatchMessageW(&msg);
                    }
                }
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            })
            .map_err(|e| BackendError {
                code: "display_watch_spawn_failed".to_owned(),
                message: e.to_string(),
            })?;

        let thread_id = ready_rx.recv().map_err(|_| BackendError {
            code: "display_watch_init_dropped".to_owned(),
            message: "display-change watcher exited before init".to_owned(),
        })??;

        Ok(DisplayChangeWatcher {
            generation,
            thread_id,
            join: Some(join),
        })
    }

    pub(super) fn stop_impl(thread_id: u32, join: &mut Option<JoinHandle<()>>) {
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
        }
        if let Some(handle) = join.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard) = slot().lock() {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn display_change_watcher_starts_and_stops_cleanly() {
        use super::DisplayChangeWatcher;

        let watcher = DisplayChangeWatcher::start(None).expect("watcher start");
        assert_eq!(watcher.generation(), 0);
        drop(watcher);
    }
}
