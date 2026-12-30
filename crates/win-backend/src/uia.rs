//! Accessibility snapshot sanitization and Win32 `EnumChildWindows` backend.
//!
//! Security guarantees:
//! - Password controls (`ES_PASSWORD` or `RawAxNode::is_password == true`) NEVER
//!   have their values read or forwarded to the planner or `AxFocus`.
//! - Sensitive top-level windows (password managers, Credential Manager, or
//!   unreadable process names) fail closed and refuse control text extraction.
//! - Layer priority (`dialog` > `sheet` > `popover` > `menu` > base) keeps
//!   active confirmation dialogs visible within [`MAX_AX_ELEMENTS`].
//!
//! Note: Uses pure Win32 `EnumChildWindows` + `ES_PASSWORD` via the already-pinned
//! `windows-sys` crate. Richer Chromium/WPF `IUIAutomationCacheRequest` walking
//! plugs into the exact same [`AxBackend`] trait later if the `windows` COM
//! crate is approved.

use helldive_protocol::traits::{
    AxBackend, AxElement, AxFocus, AxSnapshot, BackendError, BoxFuture,
};

/// Hard cap on elements included in a single [`AxSnapshot`].
pub const MAX_AX_ELEMENTS: usize = 512;

/// Unsanitized accessibility node prior to privacy filtering, layer ordering,
/// and element-count capping.
#[derive(Debug, Clone, PartialEq)]
pub struct RawAxNode {
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub bounds: [f64; 4],
    pub enabled: bool,
    pub focused: bool,
    pub is_password: bool,
    pub layer: Option<String>,
    pub dialog: Option<String>,
    pub ancestor: Option<String>,
    pub help: Option<String>,
}

fn layer_rank(layer: Option<&str>) -> u8 {
    match layer.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("dialog") => 0,
        Some("sheet") => 1,
        Some("popover") => 2,
        Some("menu") => 3,
        _ => 4,
    }
}

/// Sanitizes raw nodes into a protocol [`AxSnapshot`]:
/// 1. Strips `value` on any node marked `is_password`.
/// 2. Orders stably by layer priority (`dialog` > `sheet` > `popover` > `menu` > base).
/// 3. Truncates to [`MAX_AX_ELEMENTS`] and sets `truncated = true` when clipped.
/// 4. Assigns sequential 1-based element IDs and builds `focus` safely.
#[must_use]
pub fn sanitize_ax_snapshot(nodes: Vec<RawAxNode>, focus_idx: Option<usize>) -> AxSnapshot {
    let focus = focus_idx
        .and_then(|idx| nodes.get(idx))
        .or_else(|| nodes.iter().find(|n| n.focused))
        .map(|node| AxFocus {
            role: node.role.clone(),
            title: if node.is_password {
                // Never expose password-field contents even if mis-placed in `name`.
                "Password field".to_owned()
            } else {
                node.name.clone()
            },
            context: node.dialog.clone().or_else(|| node.ancestor.clone()),
            after_cmd: None,
        });

    let mut ordered: Vec<(u8, usize, RawAxNode)> = nodes
        .into_iter()
        .enumerate()
        .map(|(i, n)| (layer_rank(n.layer.as_deref()), i, n))
        .collect();
    ordered.sort_by_key(|(rank, orig_idx, _)| (*rank, *orig_idx));

    let truncated = ordered.len() > MAX_AX_ELEMENTS;
    let elements = ordered
        .into_iter()
        .take(MAX_AX_ELEMENTS)
        .enumerate()
        .map(|(i, (_, _, node))| AxElement {
            id: (i + 1) as u32,
            role: node.role,
            name: if node.is_password {
                "Password field".to_owned()
            } else {
                node.name
            },
            value: if node.is_password { None } else { node.value },
            bounds: node.bounds,
            enabled: node.enabled,
            focused: node.focused,
            layer: node.layer,
            dialog: node.dialog,
            ancestor: node.ancestor,
            help: node.help,
        })
        .collect();

    AxSnapshot {
        elements,
        focus,
        unchanged: false,
        truncated,
    }
}

/// Maps a Win32 control class name to a concise accessibility role.
#[must_use]
pub fn map_win32_class_role(class_name: &str) -> &'static str {
    let lower = class_name.trim().to_ascii_lowercase();
    if lower == "edit" || lower.contains("richedit") {
        "textbox"
    } else if lower == "button" {
        "button"
    } else if lower == "listbox" {
        "listbox"
    } else if lower == "combobox" {
        "combobox"
    } else if lower == "static" {
        "text"
    } else if lower.contains("listview") {
        "list"
    } else if lower.contains("treeview") {
        "tree"
    } else if lower.contains("trackbar") {
        "slider"
    } else if lower.contains("tabcontrol") {
        "tablist"
    } else {
        "control"
    }
}

/// Real Win32 `EnumChildWindows` accessibility snapshot backend.
#[derive(Debug, Default)]
pub struct Win32AxBackend;

impl Win32AxBackend {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
impl AxBackend for Win32AxBackend {
    fn snapshot<'a>(
        &'a self,
        target_app: Option<&'a str>,
    ) -> BoxFuture<'a, Result<AxSnapshot, BackendError>> {
        let target = target_app.map(ToOwned::to_owned);
        Box::pin(async move { sys::snapshot_impl(target.as_deref()) })
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use helldive_privacy::occlusion::{OcclusionConfig, Rect, WindowSnapshot, is_sensitive_window};
    use helldive_protocol::traits::{AxSnapshot, BackendError};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ES_PASSWORD, EnumChildWindows, GWL_STYLE, GetClassNameW, GetForegroundWindow,
        GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible,
    };

    use super::{RawAxNode, map_win32_class_role, sanitize_ax_snapshot};
    use crate::winlist::enumerate_windows;

    fn read_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        // SAFETY: `buf` capacity matches `buf.len() as i32`.
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_control_text(hwnd: HWND) -> String {
        // SAFETY: callers strictly skip `ES_PASSWORD` controls and sensitive windows.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let capped = (len as usize).min(256);
        let mut buf = vec![0u16; capped + 1];
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    unsafe extern "system" fn child_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` points to the live `Vec<RawAxNode>`.
        let nodes = unsafe { &mut *(lparam as *mut Vec<RawAxNode>) };

        // SAFETY: standard Win32 child window queries.
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let class_name = read_class_name(hwnd);
        let role = map_win32_class_role(&class_name);
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        let is_password = role == "textbox" && (style & (ES_PASSWORD as u32)) != 0;
        let enabled = unsafe { IsWindowEnabled(hwnd) } != 0;

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let _ = unsafe { GetWindowRect(hwnd, &mut rc) };

        // Strictly never call GetWindowTextW on ES_PASSWORD controls.
        let (name, value) = if is_password {
            ("Password".to_owned(), None)
        } else {
            let text = read_control_text(hwnd);
            if role == "textbox" {
                (class_name, (!text.is_empty()).then_some(text))
            } else {
                (text, None)
            }
        };

        nodes.push(RawAxNode {
            role: role.to_owned(),
            name,
            value,
            bounds: [
                f64::from(rc.left),
                f64::from(rc.top),
                f64::from(rc.right.saturating_sub(rc.left)),
                f64::from(rc.bottom.saturating_sub(rc.top)),
            ],
            enabled,
            focused: false,
            is_password,
            layer: None,
            dialog: None,
            ancestor: None,
            help: None,
        });
        1
    }

    pub(super) fn snapshot_impl(target_app: Option<&str>) -> Result<AxSnapshot, BackendError> {
        let windows = enumerate_windows()?;
        let target_info = if let Some(raw) = target_app.map(str::trim).filter(|s| !s.is_empty()) {
            let needle = raw.to_ascii_lowercase();
            windows.into_iter().find(|w| {
                w.exe.to_ascii_lowercase() == needle
                    || w.exe.to_ascii_lowercase().contains(&needle)
                    || w.title.to_ascii_lowercase().contains(&needle)
            })
        } else {
            // SAFETY: reads currently active foreground window handle.
            let fg = unsafe { GetForegroundWindow() };
            if fg.is_null() {
                None
            } else {
                let mut pid = 0u32;
                unsafe {
                    let _ = GetWindowThreadProcessId(fg, &mut pid);
                }
                windows
                    .into_iter()
                    .find(|w| w.hwnd == fg as isize && w.pid == pid)
            }
        };

        let Some(win) = target_info else {
            return Err(BackendError {
                code: "ax_target_not_found".to_owned(),
                message: "no matching visible window for accessibility snapshot".to_owned(),
            });
        };

        let snap = WindowSnapshot {
            hwnd: win.hwnd as u64,
            exe_name: (!win.exe.is_empty()).then_some(win.exe.clone()),
            title: Some(win.title.clone()),
            bounds: Some(Rect {
                left: win.bounds[0],
                top: win.bounds[1],
                right: win.bounds[2],
                bottom: win.bounds[3],
            }),
            is_visible: win.is_visible,
            is_minimized: false,
            is_cloaked: win.cloaked,
            is_click_through_overlay: false,
            is_excluded_from_capture: false,
            is_opaque_confirmed: true,
        };
        if is_sensitive_window(&snap, &OcclusionConfig::default()) {
            return Err(BackendError {
                code: "sensitive_window_blocked".to_owned(),
                message: "refusing to read accessibility controls from a sensitive window"
                    .to_owned(),
            });
        }

        let mut nodes = Vec::new();
        // SAFETY: `nodes` outlives synchronous `EnumChildWindows`.
        unsafe {
            let _ = EnumChildWindows(
                win.hwnd as HWND,
                Some(child_cb),
                (&mut nodes as *mut Vec<RawAxNode>) as LPARAM,
            );
        }
        Ok(sanitize_ax_snapshot(nodes, None))
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_AX_ELEMENTS, RawAxNode, map_win32_class_role, sanitize_ax_snapshot};

    fn node(
        role: &str,
        name: &str,
        value: Option<&str>,
        layer: Option<&str>,
        is_password: bool,
    ) -> RawAxNode {
        RawAxNode {
            role: role.to_owned(),
            name: name.to_owned(),
            value: value.map(ToOwned::to_owned),
            bounds: [0.0, 0.0, 100.0, 24.0],
            enabled: true,
            focused: false,
            is_password,
            layer: layer.map(ToOwned::to_owned),
            dialog: None,
            ancestor: None,
            help: None,
        }
    }

    #[test]
    fn strips_password_values_and_orders_layers() {
        let mut pw = node(
            "textbox",
            "CANARY-SECRET-123",
            Some("CANARY-SECRET-123"),
            None,
            true,
        );
        pw.focused = true;
        let base = node("textbox", "Search", Some("hello"), None, false);
        let menu = node("menuitem", "Menu", None, Some("menu"), false);
        let dialog = node("button", "Confirm", None, Some("dialog"), false);

        let snap = sanitize_ax_snapshot(vec![base, menu, pw, dialog], None);
        assert_eq!(snap.elements.len(), 4);
        assert_eq!(snap.elements[0].name, "Confirm");
        assert_eq!(snap.elements[1].name, "Menu");
        let search = snap
            .elements
            .iter()
            .find(|e| e.name == "Search")
            .expect("search element");
        assert_eq!(search.value.as_deref(), Some("hello"));
        let pw_elem = snap
            .elements
            .iter()
            .find(|e| e.name == "Password field")
            .expect("pw element");
        assert_eq!(pw_elem.value, None);
        assert!(!format!("{snap:?}").contains("CANARY-SECRET-123"));
        assert_eq!(
            snap.focus.as_ref().map(|f| f.title.as_str()),
            Some("Password field")
        );
    }

    #[test]
    fn truncates_to_max_ax_elements_and_maps_win32_classes() {
        let nodes: Vec<RawAxNode> = (0..(MAX_AX_ELEMENTS + 25))
            .map(|i| node("button", &format!("Btn {i}"), None, None, false))
            .collect();
        let snap = sanitize_ax_snapshot(nodes, None);
        assert!(snap.truncated);
        assert_eq!(snap.elements.len(), MAX_AX_ELEMENTS);
        assert_eq!(snap.elements[0].id, 1);
        assert_eq!(
            snap.elements[MAX_AX_ELEMENTS - 1].id,
            MAX_AX_ELEMENTS as u32
        );

        assert_eq!(map_win32_class_role("Edit"), "textbox");
        assert_eq!(map_win32_class_role("RichEdit50W"), "textbox");
        assert_eq!(map_win32_class_role("Button"), "button");
        assert_eq!(map_win32_class_role("ListBox"), "listbox");
    }
}
