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

impl Win32UiaComBackend {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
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
        CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Subtree,
        UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
        UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_EditControlTypeId,
        UIA_HasKeyboardFocusPropertyId, UIA_HelpTextPropertyId, UIA_HyperlinkControlTypeId,
        UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
        UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId,
        UIA_NamePropertyId, UIA_SliderControlTypeId, UIA_TabItemControlTypeId,
        UIA_TextControlTypeId, UIA_TreeItemControlTypeId, UIA_WindowControlTypeId,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    use crate::uia::{MAX_AX_ELEMENTS, RawAxNode, sanitize_ax_snapshot};
    use crate::winlist::{WindowInfo, enumerate_windows, filter_private_candidate};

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

    fn elem_to_raw(el: &IUIAutomationElement) -> Option<RawAxNode> {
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
            layer: None,
            dialog: None,
            ancestor: None,
            help,
        })
    }

    pub(super) fn snapshot_impl(target_app: Option<&str>) -> Result<AxSnapshot, BackendError> {
        let win = resolve_target_window(target_app)?;
        ensure_not_sensitive(&win)?;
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
                && let Some(node) = elem_to_raw(&el)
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
