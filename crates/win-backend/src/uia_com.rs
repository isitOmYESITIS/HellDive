//! COM UI Automation backend (`IUIAutomation` + `IUIAutomationCacheRequest`).
//!
//! Security guarantees:
//! - Sensitive top-level windows (password managers, Credential Manager, or
//!   unreadable process names) fail closed before calling UIA.
//! - `UIA_IsPasswordPropertyId` is checked FIRST on every cached element; when
//!   `true`, neither `Name` nor `ValuePattern` is ever exposed.
//! - Single batched `FindAllBuildCache` RPC capped at `MAX_AX_ELEMENTS` (`512`)
//!   prevents sluggish per-node cross-process COM chatter on Chromium/WPF apps.

use helldive_protocol::traits::{AxBackend, AxSnapshot, BackendError, BoxFuture};

/// Real Windows COM `IUIAutomation` + `IUIAutomationCacheRequest` backend.
#[derive(Debug, Default)]
pub struct Win32UiaComBackend;

/// Background UIA control pattern action dispatched without moving the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiaBackgroundAction {
    Invoke,
    Toggle,
    Select,
    Expand,
    Collapse,
    Focus,
    SetValue(String),
}

impl Win32UiaComBackend {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Reads a sanitized UIA snapshot scoped strictly to `raw_hwnd`.
    #[cfg(windows)]
    pub fn snapshot_for_hwnd(raw_hwnd: isize) -> Result<AxSnapshot, BackendError> {
        sys::snapshot_hwnd_impl(raw_hwnd)
    }
}

/// Checks via COM UIA whether the globally focused element is a password input
/// so capture can fail closed (`frames_held`) on browser/app password fields.
#[cfg(windows)]
#[must_use]
pub fn is_browser_password_focused() -> bool {
    sys::is_password_focused_impl()
}

/// Executes a Background UIA pattern action against the first matching enabled,
/// non-password element inside `hwnd`. Always refuses sensitive windows and
/// password controls.
#[cfg(windows)]
pub fn uia_perform_background_action(
    hwnd: isize,
    name_query: &str,
    action: &UiaBackgroundAction,
) -> Result<(), BackendError> {
    sys::perform_action_impl(hwnd, None, name_query, action)
}

/// Same as [`uia_perform_background_action`], additionally verifying the
/// target window's `(pid, start_time_100ns)` via `check_stale_target` first.
#[cfg(windows)]
pub fn uia_perform_background_action_checked(
    hwnd: isize,
    expected_pid: u32,
    expected_start_100ns: Option<u64>,
    name_query: &str,
    action: &UiaBackgroundAction,
) -> Result<(), BackendError> {
    sys::perform_action_impl(
        hwnd,
        Some((expected_pid, expected_start_100ns)),
        name_query,
        action,
    )
}

#[cfg(windows)]
impl AxBackend for Win32UiaComBackend {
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
    use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
        IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
        IUIAutomationValuePattern, TreeScope_Subtree, UIA_BoundingRectanglePropertyId,
        UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
        UIA_ControlTypePropertyId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
        UIA_EditControlTypeId, UIA_ExpandCollapsePatternId, UIA_HasKeyboardFocusPropertyId,
        UIA_HelpTextPropertyId, UIA_HyperlinkControlTypeId, UIA_InvokePatternId,
        UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
        UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_MenuControlTypeId,
        UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_SelectionItemPatternId,
        UIA_SliderControlTypeId, UIA_TabItemControlTypeId, UIA_TextControlTypeId,
        UIA_TogglePatternId, UIA_TreeItemControlTypeId, UIA_ValuePatternId,
        UIA_WindowControlTypeId, UIA_WindowIsModalPropertyId,
    };
    use windows::core::BSTR;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    use super::UiaBackgroundAction;

    use crate::uia::{MAX_AX_ELEMENTS, RawAxNode, sanitize_ax_snapshot};
    use crate::winlist::{
        WindowInfo, check_stale_target, enumerate_windows, filter_private_candidate,
    };

    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        fn init_mta() -> Result<Self, BackendError> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(BackendError {
                    code: "com_init_failed".to_owned(),
                    message: format!("CoInitializeEx failed: {hr:?}"),
                })
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn uia_role(control_type: i32) -> &'static str {
        match control_type {
            x if x == UIA_ButtonControlTypeId.0 => "button",
            x if x == UIA_EditControlTypeId.0 => "textbox",
            x if x == UIA_CheckBoxControlTypeId.0 => "checkbox",
            x if x == UIA_ComboBoxControlTypeId.0 => "combobox",
            x if x == UIA_DataItemControlTypeId.0 => "listitem",
            x if x == UIA_DocumentControlTypeId.0 => "document",
            x if x == UIA_HyperlinkControlTypeId.0 => "link",
            x if x == UIA_ListControlTypeId.0 => "list",
            x if x == UIA_ListItemControlTypeId.0 => "listitem",
            x if x == UIA_MenuItemControlTypeId.0 => "menuitem",
            x if x == UIA_SliderControlTypeId.0 => "slider",
            x if x == UIA_TabItemControlTypeId.0 => "tab",
            x if x == UIA_TextControlTypeId.0 => "text",
            x if x == UIA_TreeItemControlTypeId.0 => "treeitem",
            x if x == UIA_WindowControlTypeId.0 => "window",
            _ => "control",
        }
    }

    fn resolve_target_window(target_app: Option<&str>) -> Result<WindowInfo, BackendError> {
        let windows = enumerate_windows()?;
        if let Some(target) = target_app.map(str::trim).filter(|s| !s.is_empty()) {
            let needle = target.to_ascii_lowercase();
            return windows
                .into_iter()
                .find(|w| {
                    filter_private_candidate(w).is_ok()
                        && (w.exe.to_ascii_lowercase() == needle
                            || w.exe.to_ascii_lowercase().contains(&needle)
                            || w.title.to_ascii_lowercase().contains(&needle))
                })
                .ok_or_else(|| BackendError {
                    code: "no_target_app".to_owned(),
                    message: format!("no visible target window matched `{target}`"),
                });
        }
        let fg = unsafe { GetForegroundWindow() } as isize;
        if fg == 0 {
            return Err(BackendError {
                code: "no_foreground_window".to_owned(),
                message: "no foreground window available for UIA snapshot".to_owned(),
            });
        }
        windows
            .into_iter()
            .find(|w| w.hwnd == fg)
            .ok_or_else(|| BackendError {
                code: "unknown_foreground_window".to_owned(),
                message: "foreground window owner could not be verified (failing closed)"
                    .to_owned(),
            })
    }

    fn ensure_not_sensitive(win: &WindowInfo) -> Result<(), BackendError> {
        let snap = WindowSnapshot {
            hwnd: win.hwnd as u64,
            exe_name: (!win.exe.trim().is_empty()).then(|| win.exe.clone()),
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
                code: "secure_window_blocked".to_owned(),
                message: "refusing UIA snapshot on a sensitive or credential window".to_owned(),
            });
        }
        Ok(())
    }

    fn elem_layer(control_type: i32, el: &IUIAutomationElement) -> Option<String> {
        if control_type == UIA_MenuControlTypeId.0 || control_type == UIA_MenuItemControlTypeId.0 {
            return Some("menu".to_owned());
        }
        if control_type == UIA_WindowControlTypeId.0 {
            let is_modal = unsafe { el.GetCachedPropertyValue(UIA_WindowIsModalPropertyId) }.ok();
            let modal_flag = is_modal.is_some_and(|v| v.to_string() == "true");
            if modal_flag {
                return Some("dialog".to_owned());
            }
        }
        None
    }

    fn walk_ancestor_and_dialog(
        uia: &IUIAutomation,
        el: &IUIAutomationElement,
    ) -> (Option<String>, Option<String>) {
        let Ok(walker) = (unsafe { uia.ControlViewWalker() }) else {
            return (None, None);
        };
        let mut ancestor: Option<String> = None;
        let mut dialog: Option<String> = None;
        let mut cur = unsafe { walker.GetParentElement(el) }.ok();
        for _ in 0..4 {
            let Some(parent) = cur else {
                break;
            };
            let p_name = unsafe { parent.CurrentName() }
                .map(|b| String::from_utf16_lossy(&b))
                .unwrap_or_default();
            let p_type = unsafe { parent.CurrentControlType() }
                .map(|c| c.0)
                .unwrap_or(0);
            let trimmed = p_name.trim();
            if !trimmed.is_empty() && ancestor.is_none() {
                ancestor = Some(trimmed.to_owned());
            }
            if !trimmed.is_empty() && p_type == UIA_WindowControlTypeId.0 && dialog.is_none() {
                dialog = Some(trimmed.to_owned());
            }
            if ancestor.is_some() && dialog.is_some() {
                break;
            }
            cur = unsafe { walker.GetParentElement(&parent) }.ok();
        }
        (ancestor, dialog)
    }

    fn elem_to_raw(uia: &IUIAutomation, el: &IUIAutomationElement) -> Option<RawAxNode> {
        if unsafe { el.CachedIsOffscreen() }
            .ok()
            .is_some_and(|b| b.as_bool())
        {
            return None;
        }
        let is_password = unsafe { el.CachedIsPassword() }
            .ok()
            .is_some_and(|b| b.as_bool());
        let rect = unsafe { el.CachedBoundingRectangle() }.ok()?;
        let w = (rect.right - rect.left) as f64;
        let h = (rect.bottom - rect.top) as f64;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let control_type = unsafe { el.CachedControlType() }.map(|c| c.0).unwrap_or(0);
        let enabled = unsafe { el.CachedIsEnabled() }
            .ok()
            .is_some_and(|b| b.as_bool());
        let focused = unsafe { el.CachedHasKeyboardFocus() }
            .ok()
            .is_some_and(|b| b.as_bool());
        let layer = elem_layer(control_type, el);
        let (ancestor, dialog) = if is_password {
            (None, None)
        } else {
            walk_ancestor_and_dialog(uia, el)
        };
        let (name, help) = if is_password {
            // Never inspect password control names or help strings.
            (String::new(), None)
        } else {
            let n = unsafe { el.CachedName() }
                .map(|b| String::from_utf16_lossy(&b))
                .unwrap_or_default();
            let h = unsafe { el.CachedHelpText() }
                .ok()
                .map(|b| String::from_utf16_lossy(&b))
                .filter(|s| !s.trim().is_empty());
            (n, h)
        };
        Some(RawAxNode {
            role: uia_role(control_type).to_owned(),
            name,
            value: None,
            bounds: [
                rect.left as f64,
                rect.top as f64,
                rect.right as f64,
                rect.bottom as f64,
            ],
            enabled,
            focused,
            is_password,
            layer,
            dialog,
            ancestor,
            help,
        })
    }

    pub(super) fn is_password_focused_impl() -> bool {
        let Ok(_com) = ComGuard::init_mta() else {
            return false;
        };
        let Ok(uia): Result<IUIAutomation, _> =
            (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
        else {
            return false;
        };
        let Ok(el) = (unsafe { uia.GetFocusedElement() }) else {
            return false;
        };
        unsafe { el.CurrentIsPassword() }
            .ok()
            .is_some_and(|b| b.as_bool())
    }

    pub(super) fn perform_action_impl(
        raw_hwnd: isize,
        expected_owner: Option<(u32, Option<u64>)>,
        name_query: &str,
        action: &UiaBackgroundAction,
    ) -> Result<(), BackendError> {
        let needle = name_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Err(BackendError {
                code: "empty_element_query".to_owned(),
                message: "UIA background action requires a non-empty element name".to_owned(),
            });
        }
        if let Some((pid, start)) = expected_owner
            && check_stale_target(raw_hwnd, pid, start)
        {
            return Err(BackendError {
                code: "stale_target".to_owned(),
                message: "target window closed or owner process changed".to_owned(),
            });
        }
        let win = enumerate_windows()?
            .into_iter()
            .find(|w| w.hwnd == raw_hwnd)
            .ok_or_else(|| BackendError {
                code: "stale_target".to_owned(),
                message: "target window no longer exists".to_owned(),
            })?;
        ensure_not_sensitive(&win)?;
        let _com = ComGuard::init_mta()?;
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(
                |e| BackendError {
                    code: "uia_init_failed".to_owned(),
                    message: e.to_string(),
                },
            )?;
        let root = unsafe { uia.ElementFromHandle(HWND(raw_hwnd as *mut _)) }.map_err(|e| {
            BackendError {
                code: "uia_root_failed".to_owned(),
                message: e.to_string(),
            }
        })?;
        let cond = unsafe { uia.ControlViewCondition() }.map_err(|e| BackendError {
            code: "uia_condition_failed".to_owned(),
            message: e.to_string(),
        })?;
        let found =
            unsafe { root.FindAll(TreeScope_Subtree, &cond) }.map_err(|e| BackendError {
                code: "uia_query_failed".to_owned(),
                message: e.to_string(),
            })?;
        let count = unsafe { found.Length() }.map_err(|e| BackendError {
            code: "uia_length_failed".to_owned(),
            message: e.to_string(),
        })?;
        for i in 0..count.min(MAX_AX_ELEMENTS as i32) {
            let Ok(el) = (unsafe { found.GetElement(i) }) else {
                continue;
            };
            if unsafe { el.CurrentIsPassword() }
                .ok()
                .is_some_and(|b| b.as_bool())
            {
                continue;
            }
            let name = unsafe { el.CurrentName() }
                .map(|b| String::from_utf16_lossy(&b))
                .unwrap_or_default();
            if name.trim().to_ascii_lowercase() != needle {
                continue;
            }
            if !unsafe { el.CurrentIsEnabled() }
                .ok()
                .is_some_and(|b| b.as_bool())
            {
                return Err(BackendError {
                    code: "element_disabled".to_owned(),
                    message: format!("element `{name_query}` is disabled"),
                });
            }
            match action {
                UiaBackgroundAction::Focus => {
                    unsafe { el.SetFocus() }.map_err(|e| BackendError {
                        code: "ax_focus_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::Invoke => {
                    let pat: IUIAutomationInvokePattern = unsafe {
                        el.GetCurrentPatternAs(UIA_InvokePatternId)
                    }
                    .map_err(|e| BackendError {
                        code: "uia_pattern_missing".to_owned(),
                        message: e.to_string(),
                    })?;
                    unsafe { pat.Invoke() }.map_err(|e| BackendError {
                        code: "uia_invoke_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::Toggle => {
                    let pat: IUIAutomationTogglePattern = unsafe {
                        el.GetCurrentPatternAs(UIA_TogglePatternId)
                    }
                    .map_err(|e| BackendError {
                        code: "uia_pattern_missing".to_owned(),
                        message: e.to_string(),
                    })?;
                    unsafe { pat.Toggle() }.map_err(|e| BackendError {
                        code: "uia_toggle_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::Select => {
                    let pat: IUIAutomationSelectionItemPattern =
                        unsafe { el.GetCurrentPatternAs(UIA_SelectionItemPatternId) }.map_err(
                            |e| BackendError {
                                code: "uia_pattern_missing".to_owned(),
                                message: e.to_string(),
                            },
                        )?;
                    unsafe { pat.Select() }.map_err(|e| BackendError {
                        code: "uia_select_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::Expand => {
                    let pat: IUIAutomationExpandCollapsePattern =
                        unsafe { el.GetCurrentPatternAs(UIA_ExpandCollapsePatternId) }.map_err(
                            |e| BackendError {
                                code: "uia_pattern_missing".to_owned(),
                                message: e.to_string(),
                            },
                        )?;
                    unsafe { pat.Expand() }.map_err(|e| BackendError {
                        code: "uia_expand_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::Collapse => {
                    let pat: IUIAutomationExpandCollapsePattern =
                        unsafe { el.GetCurrentPatternAs(UIA_ExpandCollapsePatternId) }.map_err(
                            |e| BackendError {
                                code: "uia_pattern_missing".to_owned(),
                                message: e.to_string(),
                            },
                        )?;
                    unsafe { pat.Collapse() }.map_err(|e| BackendError {
                        code: "uia_collapse_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
                UiaBackgroundAction::SetValue(text) => {
                    let pat: IUIAutomationValuePattern = unsafe {
                        el.GetCurrentPatternAs(UIA_ValuePatternId)
                    }
                    .map_err(|e| BackendError {
                        code: "uia_pattern_missing".to_owned(),
                        message: e.to_string(),
                    })?;
                    let bstr = BSTR::from(text.as_str());
                    unsafe { pat.SetValue(&bstr) }.map_err(|e| BackendError {
                        code: "uia_value_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                }
            }
            return Ok(());
        }
        Err(BackendError {
            code: "element_not_found".to_owned(),
            message: format!("no non-password UIA element matched `{name_query}`"),
        })
    }

    pub(super) fn snapshot_impl(target_app: Option<&str>) -> Result<AxSnapshot, BackendError> {
        let win = resolve_target_window(target_app)?;
        snapshot_window_impl(&win)
    }

    pub(super) fn snapshot_hwnd_impl(raw_hwnd: isize) -> Result<AxSnapshot, BackendError> {
        let win = enumerate_windows()?
            .into_iter()
            .find(|w| w.hwnd == raw_hwnd)
            .ok_or_else(|| BackendError {
                code: "stale_target".to_owned(),
                message: "target window no longer exists".to_owned(),
            })?;
        snapshot_window_impl(&win)
    }

    fn snapshot_window_impl(win: &WindowInfo) -> Result<AxSnapshot, BackendError> {
        ensure_not_sensitive(win)?;
        let _com = ComGuard::init_mta()?;

        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(
                |e| BackendError {
                    code: "uia_init_failed".to_owned(),
                    message: e.to_string(),
                },
            )?;
        let root = unsafe { uia.ElementFromHandle(HWND(win.hwnd as *mut _)) }.map_err(|e| {
            BackendError {
                code: "uia_root_failed".to_owned(),
                message: e.to_string(),
            }
        })?;
        let cache = unsafe { uia.CreateCacheRequest() }.map_err(|e| BackendError {
            code: "uia_cache_failed".to_owned(),
            message: e.to_string(),
        })?;
        for prop in [
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_HelpTextPropertyId,
            UIA_WindowIsModalPropertyId,
        ] {
            let _ = unsafe { cache.AddProperty(prop) };
        }
        let cond = unsafe { uia.ControlViewCondition() }.map_err(|e| BackendError {
            code: "uia_condition_failed".to_owned(),
            message: e.to_string(),
        })?;
        let found =
            unsafe { root.FindAllBuildCache(TreeScope_Subtree, &cond, &cache) }.map_err(|e| {
                BackendError {
                    code: "uia_query_failed".to_owned(),
                    message: e.to_string(),
                }
            })?;
        let count = unsafe { found.Length() }.map_err(|e| BackendError {
            code: "uia_length_failed".to_owned(),
            message: e.to_string(),
        })?;
        let mut raw_nodes = Vec::with_capacity((count as usize).min(MAX_AX_ELEMENTS));
        let mut focus_idx = None;
        for i in 0..count {
            if raw_nodes.len() > MAX_AX_ELEMENTS {
                break;
            }
            if let Ok(el) = unsafe { found.GetElement(i) }
                && let Some(node) = elem_to_raw(&uia, &el)
            {
                if node.focused && focus_idx.is_none() {
                    focus_idx = Some(raw_nodes.len());
                }
                raw_nodes.push(node);
            }
        }
        Ok(sanitize_ax_snapshot(raw_nodes, focus_idx))
    }
}
