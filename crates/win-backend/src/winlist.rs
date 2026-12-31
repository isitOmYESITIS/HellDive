//! Windows top-level window enumeration, DPI scaling, PID-reuse verification,
//! and Private-mode eligibility checks.

use helldive_privacy::check_private_target_exe;
#[cfg(windows)]
use helldive_protocol::traits::BackendError;

/// Metadata snapshot of a single visible Windows top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    /// Process creation timestamp (100-ns intervals since 1601-01-01 UTC) used
    /// to detect PID reuse across captures and actions.
    pub start_time_100ns: Option<u64>,
    pub exe: String,
    pub title: String,
    /// Extended frame bounds `[left, top, right, bottom]` in physical pixels.
    pub bounds: [i32; 4],
    pub dpi: u32,
    pub elevated: bool,
    pub cloaked: bool,
    pub is_visible: bool,
}

impl WindowInfo {
    /// Converts window DPI into a safe scale factor (`1.0` fallback if zero).
    #[must_use]
    pub fn scale_factor(&self) -> f64 {
        if self.dpi == 0 {
            1.0
        } else {
            f64::from(self.dpi) / 96.0
        }
    }

    #[must_use]
    pub const fn width_px(&self) -> i32 {
        self.bounds[2].saturating_sub(self.bounds[0])
    }

    #[must_use]
    pub const fn height_px(&self) -> i32 {
        self.bounds[3].saturating_sub(self.bounds[1])
    }
}

/// Checks whether a discovered window is eligible for Private-mode capture.
///
/// Rejects invisible, cloaked, zero-area, empty-exe, and blocked host executables
/// (`WindowsTerminal.exe`, `ApplicationFrameHost.exe`, etc. via
/// `helldive_privacy::check_private_target_exe`).
pub fn filter_private_candidate(win: &WindowInfo) -> Result<(), &'static str> {
    if !win.is_visible {
        return Err("window is not visible");
    }
    if win.cloaked {
        return Err("window is cloaked by DWM");
    }
    if win.width_px() <= 0 || win.height_px() <= 0 {
        return Err("window has zero or negative bounds");
    }
    let exe = win.exe.trim();
    if exe.is_empty() {
        return Err("window executable name is unavailable");
    }
    check_private_target_exe(exe).map_err(|_| "executable is blocked in Private mode")?;
    Ok(())
}

/// Returns `true` when the recorded owner process does not match a newly
/// queried `(pid, start_time_100ns)` pair (fail-closed on missing timestamps).
#[must_use]
pub const fn detect_pid_reuse(
    expected_pid: u32,
    expected_start_100ns: Option<u64>,
    actual_pid: u32,
    actual_start_100ns: Option<u64>,
) -> bool {
    if expected_pid != actual_pid {
        return true;
    }
    match (expected_start_100ns, actual_start_100ns) {
        (Some(a), Some(b)) => a != b,
        _ => true,
    }
}

/// Virtual desktop bounds in physical pixels (supports negative multi-monitor origins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualDisplayBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Queries the live Windows virtual desktop bounds (safe to call on `WM_DISPLAYCHANGE`).
#[cfg(windows)]
#[must_use]
pub fn query_virtual_screen() -> VirtualDisplayBounds {
    sys::query_virtual_screen_impl()
}

/// Returns `true` when the currently active foreground window belongs to an
/// elevated/admin process (UIPI blocks non-elevated hooks and input injection).
#[cfg(windows)]
#[must_use]
pub fn is_foreground_window_elevated() -> bool {
    sys::is_foreground_window_elevated_impl()
}

/// Builds a concise diagnostic report listing considered visible windows when
/// Private-mode matching finds no candidate for `needle`.
///
/// Includes an explicit privacy notice because window titles can contain filenames.
#[must_use]
pub fn diagnose_private_no_match(windows: &[WindowInfo], needle: &str) -> String {
    let trimmed = needle.trim();
    let mut lines = Vec::new();
    lines.push(format!(
        "No Private-mode window matched `{trimmed}`. Note: titles below may contain filenames."
    ));
    let mut shown = 0usize;
    for w in windows.iter().filter(|w| w.is_visible) {
        if shown >= 20 {
            lines.push(format!(
                "... ({} more visible windows omitted)",
                windows
                    .iter()
                    .filter(|x| x.is_visible)
                    .count()
                    .saturating_sub(shown)
            ));
            break;
        }
        let reason = filter_private_candidate(w)
            .err()
            .unwrap_or("eligible, but did not match target query");
        let title = if w.title.trim().is_empty() {
            "<untitled>"
        } else {
            w.title.trim()
        };
        let exe = if w.exe.trim().is_empty() {
            "<unknown>"
        } else {
            w.exe.trim()
        };
        lines.push(format!("  - {exe} | \"{title}\" | excluded: {reason}"));
        shown += 1;
    }
    if shown == 0 {
        lines.push("  (no visible top-level windows were returned)".to_owned());
    }
    lines.join("\n")
}

/// Enumerates visible top-level windows using Win32, DWM, and per-window DPI.
#[cfg(windows)]
pub fn enumerate_windows() -> Result<Vec<WindowInfo>, BackendError> {
    sys::enumerate_windows_impl()
}

/// Returns `true` when `hwnd` no longer exists or belongs to a different
/// `(pid, start_time_100ns)` than previously pinned (stale target / PID reuse).
#[cfg(windows)]
#[must_use]
pub fn check_stale_target(
    hwnd: isize,
    expected_pid: u32,
    expected_start_100ns: Option<u64>,
) -> bool {
    sys::check_stale_target_impl(hwnd, expected_pid, expected_start_100ns)
}

/// Resolves `(root_hwnd, pid, start_time_100ns)` for the window directly under
/// screen coordinates `(x, y)` using `WindowFromPoint` + `GetAncestor(GA_ROOT)`.
#[cfg(windows)]
#[must_use]
pub fn window_owner_at_point(x: i32, y: i32) -> Option<(isize, u32, Option<u64>)> {
    sys::window_owner_at_point_impl(x, y)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use helldive_protocol::traits::BackendError;
    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT,
    };
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GA_ROOT, GetAncestor, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        WindowFromPoint,
    };

    use super::{VirtualDisplayBounds, WindowInfo};

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is owned exclusively by this wrapper.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn filetime_to_u64(ft: FILETIME) -> u64 {
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    }

    fn read_window_title(hwnd: HWND) -> String {
        // SAFETY: `GetWindowTextLengthW` queries title length for a valid HWND.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize).saturating_add(1)];
        // SAFETY: buffer length matches `buf.len() as i32`.
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    fn read_process_metadata(pid: u32) -> (String, Option<u64>, bool) {
        if pid == 0 {
            return (String::new(), None, false);
        }
        // SAFETY: queries limited non-mutating metadata for the window owner PID.
        let raw_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw_proc.is_null() {
            return (String::new(), None, false);
        }
        let proc_handle = OwnedHandle(raw_proc);

        let mut exe = String::new();
        let mut path_buf = vec![0u16; 1024];
        let mut path_len = path_buf.len() as u32;
        // SAFETY: `path_len` is initialized to buffer capacity in UTF-16 code units.
        let ok_name = unsafe {
            QueryFullProcessImageNameW(proc_handle.0, 0, path_buf.as_mut_ptr(), &mut path_len)
        };
        if ok_name != 0 && path_len > 0 {
            let full = String::from_utf16_lossy(&path_buf[..path_len as usize]);
            exe = full.rsplit(['\\', '/']).next().unwrap_or(&full).to_owned();
        }

        let mut creation = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit = creation;
        let mut kernel = creation;
        let mut user = creation;
        // SAFETY: all four `FILETIME` pointers point to valid initialized stack values.
        let ok_time = unsafe {
            GetProcessTimes(
                proc_handle.0,
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        };
        let start_time = (ok_time != 0).then(|| filetime_to_u64(creation));

        let mut elevated = false;
        let mut raw_token: HANDLE = ptr::null_mut();
        // SAFETY: opens read-only query token for the owned process handle.
        if unsafe { OpenProcessToken(proc_handle.0, TOKEN_QUERY, &mut raw_token) } != 0
            && !raw_token.is_null()
        {
            let token = OwnedHandle(raw_token);
            let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut ret_len = 0u32;
            // SAFETY: buffer size matches `size_of::<TOKEN_ELEVATION>()`.
            let ok_tok = unsafe {
                GetTokenInformation(
                    token.0,
                    TokenElevation,
                    (&mut info as *mut TOKEN_ELEVATION).cast::<c_void>(),
                    size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
            };
            if ok_tok != 0 {
                elevated = info.TokenIsElevated != 0;
            }
        }

        (exe, start_time, elevated)
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` points to the `Vec<WindowInfo>` passed by `enumerate_windows_impl`.
        let list = unsafe { &mut *(lparam as *mut Vec<WindowInfo>) };

        // SAFETY: standard Win32 visibility query.
        let is_visible = unsafe { IsWindowVisible(hwnd) } != 0;
        if !is_visible {
            return 1;
        }

        let mut cloaked_val = 0u32;
        // SAFETY: queries `DWMWA_CLOAKED` into a properly sized `u32`.
        let cloaked = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked_val as *mut u32).cast::<c_void>(),
                size_of::<u32>() as u32,
            )
        } == 0
            && cloaked_val != 0;

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: queries extended frame bounds into a properly sized `RECT`.
        let got_ext = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rect as *mut RECT).cast::<c_void>(),
                size_of::<RECT>() as u32,
            )
        } == 0;
        if !got_ext {
            // SAFETY: fallback to `GetWindowRect` for valid HWND.
            let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
        }

        let mut pid = 0u32;
        // SAFETY: queries owning PID for `hwnd`.
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, &mut pid);
        }
        // SAFETY: queries per-window DPI (0 if unavailable).
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let title = read_window_title(hwnd);
        let (exe, start_time_100ns, elevated) = read_process_metadata(pid);

        list.push(WindowInfo {
            hwnd: hwnd as isize,
            pid,
            start_time_100ns,
            exe,
            title,
            bounds: [rect.left, rect.top, rect.right, rect.bottom],
            dpi,
            elevated,
            cloaked,
            is_visible,
        });
        1
    }

    pub(super) fn query_virtual_screen_impl() -> VirtualDisplayBounds {
        // SAFETY: pure read-only Win32 system metric queries.
        unsafe {
            VirtualDisplayBounds {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }

    pub(super) fn is_foreground_window_elevated_impl() -> bool {
        // SAFETY: reads active foreground window handle and its owning PID.
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(fg, &mut pid);
        }
        if pid == 0 {
            return false;
        }
        let (_, _, elevated) = read_process_metadata(pid);
        elevated
    }

    pub(super) fn check_stale_target_impl(
        raw_hwnd: isize,
        expected_pid: u32,
        expected_start_100ns: Option<u64>,
    ) -> bool {
        let hwnd = raw_hwnd as HWND;
        // SAFETY: read-only validity and owner metadata checks.
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return true;
        }
        let mut pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, &mut pid);
        }
        let (_, start, _) = read_process_metadata(pid);
        super::detect_pid_reuse(expected_pid, expected_start_100ns, pid, start)
    }

    pub(super) fn window_owner_at_point_impl(x: i32, y: i32) -> Option<(isize, u32, Option<u64>)> {
        // SAFETY: read-only hit-test against top-level window owning `(x, y)`.
        let hit = unsafe { WindowFromPoint(POINT { x, y }) };
        if hit.is_null() {
            return None;
        }
        let root = unsafe { GetAncestor(hit, GA_ROOT) };
        let target = if root.is_null() { hit } else { root };
        let mut pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(target, &mut pid);
        }
        if pid == 0 {
            return None;
        }
        let (_, start, _) = read_process_metadata(pid);
        Some((target as isize, pid, start))
    }

    pub(super) fn enumerate_windows_impl() -> Result<Vec<WindowInfo>, BackendError> {
        let mut list: Vec<WindowInfo> = Vec::new();
        // SAFETY: `list` outlives the synchronous `EnumWindows` callback loop.
        let ok =
            unsafe { EnumWindows(Some(enum_cb), (&mut list as *mut Vec<WindowInfo>) as LPARAM) };
        if ok == 0 {
            return Err(BackendError {
                code: "enum_windows_failed".to_owned(),
                message: "Win32 EnumWindows returned failure".to_owned(),
            });
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowInfo, detect_pid_reuse, filter_private_candidate};

    fn sample(exe: &str) -> WindowInfo {
        WindowInfo {
            hwnd: 1,
            pid: 100,
            start_time_100ns: Some(9_999),
            exe: exe.to_owned(),
            title: "Sample".to_owned(),
            bounds: [10, 20, 810, 620],
            dpi: 144,
            elevated: false,
            cloaked: false,
            is_visible: true,
        }
    }

    #[test]
    fn filters_private_candidates_computes_dpi_scale_and_detects_pid_reuse() {
        let ok = sample("Notepad.exe");
        assert!(filter_private_candidate(&ok).is_ok());
        assert!((ok.scale_factor() - 1.5).abs() < 1e-6);

        let mut cloaked = sample("Notepad.exe");
        cloaked.cloaked = true;
        assert!(filter_private_candidate(&cloaked).is_err());

        let mut zero_area = sample("Notepad.exe");
        zero_area.bounds = [10, 20, 10, 620];
        assert!(filter_private_candidate(&zero_area).is_err());

        let mut hidden = sample("Notepad.exe");
        hidden.is_visible = false;
        assert!(filter_private_candidate(&hidden).is_err());

        let terminal = sample("WindowsTerminal.exe");
        assert!(filter_private_candidate(&terminal).is_err());

        let uwp_host = sample("ApplicationFrameHost.exe");
        assert!(filter_private_candidate(&uwp_host).is_err());

        let mut zero_dpi = sample("Notepad.exe");
        zero_dpi.dpi = 0;
        assert_eq!(zero_dpi.scale_factor(), 1.0);

        assert!(!detect_pid_reuse(100, Some(9_999), 100, Some(9_999)));
        assert!(detect_pid_reuse(100, Some(9_999), 100, Some(10_000)));
        assert!(detect_pid_reuse(100, Some(9_999), 101, Some(9_999)));
        assert!(detect_pid_reuse(100, None, 100, Some(9_999)));
    }

    #[test]
    fn diagnose_no_match_lists_exclusion_reasons_and_warns_about_titles() {
        use super::diagnose_private_no_match;

        let mut term = sample("WindowsTerminal.exe");
        term.title = "project-notes.txt".to_owned();
        let mut cloaked = sample("Notepad.exe");
        cloaked.cloaked = true;
        cloaked.title = "Hidden".to_owned();
        let other = sample("Calc.exe");

        let report = diagnose_private_no_match(&[term, cloaked, other], "Firefox");
        assert!(report.contains("Firefox"));
        assert!(report.contains("may contain filenames"));
        assert!(report.contains("WindowsTerminal.exe"));
        assert!(report.contains("blocked in Private mode"));
        assert!(report.contains("cloaked by DWM"));
        assert!(report.contains("did not match target query"));
        assert!(diagnose_private_no_match(&[], "Firefox").contains("no visible top-level windows"));
    }
}
