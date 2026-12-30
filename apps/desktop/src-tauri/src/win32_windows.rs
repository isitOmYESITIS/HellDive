//! Win32 window hardening for HellDive:
//! - `WDA_EXCLUDEFROMCAPTURE` so screen capture never sees HellDive's own UI.
//! - `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`
//!   so the companion/ink overlay never steals focus or blocks normal clicks.

#![forbid(unsafe_op_in_unsafe_fn)]

use tauri::WebviewWindow;

#[cfg(windows)]
pub fn apply_capture_exclusion(window: &WebviewWindow, exclude: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    if let Ok(raw) = window.hwnd() {
        let hwnd = raw.0 as HWND;
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        // SAFETY: `hwnd` comes directly from the live Tauri WebviewWindow on the main thread.
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
}

#[cfg(not(windows))]
pub fn apply_capture_exclusion(_window: &WebviewWindow, _exclude: bool) {}

#[cfg(windows)]
pub fn configure_overlay_styles(window: &WebviewWindow, click_through: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    if let Ok(raw) = window.hwnd() {
        let hwnd = raw.0 as HWND;
        // SAFETY: `hwnd` comes directly from the live Tauri WebviewWindow.
        unsafe {
            let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            ex |= (WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
            if click_through {
                ex |= WS_EX_TRANSPARENT as isize;
            } else {
                ex &= !(WS_EX_TRANSPARENT as isize);
            }
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        }
    }
    let _ = window.set_ignore_cursor_events(click_through);
}

#[cfg(not(windows))]
pub fn configure_overlay_styles(_window: &WebviewWindow, _click_through: bool) {}

#[cfg(windows)]
pub fn configure_no_activate(window: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    if let Ok(raw) = window.hwnd() {
        let hwnd = raw.0 as HWND;
        // SAFETY: `hwnd` comes directly from the live Tauri WebviewWindow.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn configure_no_activate(_window: &WebviewWindow) {}

/// Resizes and positions the click-through overlay across the entire Windows
/// virtual screen (spanning all connected monitors, including negative origins).
#[cfg(windows)]
pub fn size_overlay_to_virtual_screen(window: &WebviewWindow) {
    use tauri::{PhysicalPosition, PhysicalSize};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    // SAFETY: `GetSystemMetrics` is a pure read-only Win32 query.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if vw > 0 && vh > 0 {
        let _ = window.set_position(PhysicalPosition::new(vx, vy));
        let _ = window.set_size(PhysicalSize::new(vw as u32, vh as u32));
    }
}

#[cfg(not(windows))]
pub fn size_overlay_to_virtual_screen(_window: &WebviewWindow) {}
