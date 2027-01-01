//! Windows input execution backend implementing [`InputBackend`] across
//! `DryRun`, `Guide`, `Background` (`PostMessageW`), and `Drive` (tagged
//! `SendInput` with pacing & LIFO [`HeldState`] cleanup).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use helldive_protocol::commands::{CommandResult, WireCommand};
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{BackendError, BoxFuture, InputBackend};

use crate::drive::{HeldMouseButton, HeldState, validate_drive_type_text};

/// Maximum wait duration allowed for a single `wait` action (ms).
pub const MAX_WAIT_ACTION_MS: u64 = 5_000;

/// Parsed wire action dispatched by [`Win32InputBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutorAction {
    Move {
        x: i32,
        y: i32,
    },
    Click {
        x: Option<i32>,
        y: Option<i32>,
        button: HeldMouseButton,
        double: bool,
    },
    Scroll {
        dx: i32,
        dy: i32,
    },
    Type {
        text: String,
    },
    Press {
        vks: Vec<u16>,
    },
    Wait {
        ms: u64,
    },
}

fn key_name_to_vk(name: &str) -> Result<u16, BackendError> {
    let lower = name.trim().to_ascii_lowercase();
    let vk = match lower.as_str() {
        "ctrl" | "control" => 0x11,
        "alt" | "menu" => 0x12,
        "shift" => 0x10,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "back" | "backspace" => 0x08,
        "esc" | "escape" => 0x1B,
        "space" => 0x20,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pgup" | "pageup" => 0x21,
        "pgdn" | "pagedown" => 0x22,
        "del" | "delete" => 0x2E,
        single if single.len() == 1 => {
            let b = single.as_bytes()[0];
            if b.is_ascii_alphanumeric() {
                u16::from(b.to_ascii_uppercase())
            } else {
                return Err(BackendError {
                    code: "unknown_key".to_owned(),
                    message: format!("unsupported key symbol: {name}"),
                });
            }
        }
        _ => {
            return Err(BackendError {
                code: "unknown_key".to_owned(),
                message: format!("unsupported key name: {name}"),
            });
        }
    };
    Ok(vk)
}

/// Parses a key chord like `"ctrl+shift+s"` or `"enter"` into ordered Win32
/// virtual-key codes.
pub fn parse_key_chord(spec: &str) -> Result<Vec<u16>, BackendError> {
    let mut vks = Vec::new();
    for part in spec.split('+') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            return Err(BackendError {
                code: "invalid_key_chord".to_owned(),
                message: "empty key token in chord".to_owned(),
            });
        }
        vks.push(key_name_to_vk(trimmed)?);
    }
    if vks.is_empty() {
        return Err(BackendError {
            code: "invalid_key_chord".to_owned(),
            message: "key chord must not be empty".to_owned(),
        });
    }
    Ok(vks)
}

fn unquote_type_arg(raw: &str) -> String {
    let trimmed = raw.trim();
    let quote = if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        Some('"')
    } else if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        Some('\'')
    } else {
        None
    };
    let Some(q) = quote else {
        return trimmed.to_owned();
    };
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(c) if c == q => out.push(c),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses one protocol `WireCommand.action` string into an [`ExecutorAction`].
pub fn parse_executor_action(action: &str) -> Result<ExecutorAction, BackendError> {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return Err(BackendError {
            code: "empty_action".to_owned(),
            message: "command action must not be empty".to_owned(),
        });
    }
    let split_idx = trimmed
        .find(|c: char| c.is_whitespace())
        .unwrap_or(trimmed.len());
    let verb = trimmed[..split_idx].to_ascii_lowercase();
    let rest = trimmed[split_idx..].trim();

    match verb.as_str() {
        "move" => {
            let nums: Vec<i32> = rest
                .split([',', ' '])
                .filter(|s| !s.is_empty())
                .map(|s| {
                    s.parse::<i32>().map_err(|_| BackendError {
                        code: "invalid_coords".to_owned(),
                        message: "move requires integer x y coordinates".to_owned(),
                    })
                })
                .collect::<Result<_, _>>()?;
            if nums.len() != 2 {
                return Err(BackendError {
                    code: "invalid_coords".to_owned(),
                    message: "move requires exactly two coordinates".to_owned(),
                });
            }
            Ok(ExecutorAction::Move {
                x: nums[0],
                y: nums[1],
            })
        }
        "click" | "right-click" | "double-click" | "middle-click" => {
            let button = match verb.as_str() {
                "right-click" => HeldMouseButton::Right,
                "middle-click" => HeldMouseButton::Middle,
                _ => HeldMouseButton::Left,
            };
            let double = verb == "double-click";
            if rest.is_empty() {
                return Ok(ExecutorAction::Click {
                    x: None,
                    y: None,
                    button,
                    double,
                });
            }
            let nums: Vec<i32> = rest
                .split([',', ' '])
                .filter(|s| !s.is_empty())
                .map(|s| {
                    s.parse::<i32>().map_err(|_| BackendError {
                        code: "invalid_coords".to_owned(),
                        message: "click coordinates must be integers".to_owned(),
                    })
                })
                .collect::<Result<_, _>>()?;
            if nums.len() != 2 {
                return Err(BackendError {
                    code: "invalid_coords".to_owned(),
                    message: "click requires zero or two coordinates".to_owned(),
                });
            }
            Ok(ExecutorAction::Click {
                x: Some(nums[0]),
                y: Some(nums[1]),
                button,
                double,
            })
        }
        "scroll" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.is_empty() {
                return Err(BackendError {
                    code: "invalid_scroll".to_owned(),
                    message: "scroll requires direction or dx dy".to_owned(),
                });
            }
            let amount = parts
                .get(1)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(120)
                .clamp(-1_200, 1_200);
            match parts[0].to_ascii_lowercase().as_str() {
                "up" => Ok(ExecutorAction::Scroll {
                    dx: 0,
                    dy: amount.abs(),
                }),
                "down" => Ok(ExecutorAction::Scroll {
                    dx: 0,
                    dy: -amount.abs(),
                }),
                "left" => Ok(ExecutorAction::Scroll {
                    dx: -amount.abs(),
                    dy: 0,
                }),
                "right" => Ok(ExecutorAction::Scroll {
                    dx: amount.abs(),
                    dy: 0,
                }),
                _ if parts.len() == 2 => {
                    let dx = parts[0].parse::<i32>().map_err(|_| BackendError {
                        code: "invalid_scroll".to_owned(),
                        message: "invalid scroll dx".to_owned(),
                    })?;
                    let dy = parts[1].parse::<i32>().map_err(|_| BackendError {
                        code: "invalid_scroll".to_owned(),
                        message: "invalid scroll dy".to_owned(),
                    })?;
                    Ok(ExecutorAction::Scroll { dx, dy })
                }
                _ => Err(BackendError {
                    code: "invalid_scroll".to_owned(),
                    message: "unsupported scroll arguments".to_owned(),
                }),
            }
        }
        "type" | "write" => {
            let text = unquote_type_arg(rest);
            validate_drive_type_text(&text)?;
            Ok(ExecutorAction::Type { text })
        }
        "press" | "key" => {
            if rest.is_empty() {
                return Err(BackendError {
                    code: "invalid_key_chord".to_owned(),
                    message: "press requires a key name".to_owned(),
                });
            }
            Ok(ExecutorAction::Press {
                vks: parse_key_chord(rest)?,
            })
        }
        "wait" => {
            let ms = rest.parse::<u64>().map_err(|_| BackendError {
                code: "invalid_wait".to_owned(),
                message: "wait requires milliseconds".to_owned(),
            })?;
            Ok(ExecutorAction::Wait {
                ms: ms.min(MAX_WAIT_ACTION_MS),
            })
        }
        _ => Err(BackendError {
            code: "unsupported_action".to_owned(),
            message: format!("unsupported executor verb: {verb}"),
        }),
    }
}

/// Pinned owner identity for Background `PostMessageW` PID-reuse verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetIdentity {
    pub hwnd: isize,
    pub pid: u32,
    pub start_time_100ns: Option<u64>,
}

/// Optional runtime abort guards consulted before every Drive-mode character.
#[derive(Debug, Clone, Default)]
pub struct DriveAbortGuards {
    pub hooks_alive: Option<Arc<AtomicBool>>,
    pub user_interrupted: Option<Arc<AtomicBool>>,
    pub require_foreground_hwnd: Option<isize>,
}

/// Normalizes physical desktop pixel coordinates `(x, y)` into the
/// `[0, 65_535]` virtual-desktop range expected by `SendInput`
/// (`MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_ABSOLUTE`), properly handling
/// negative secondary-monitor origins and mixed-DPI layouts.
#[must_use]
pub fn normalize_virtual_desktop_coord(
    x: i32,
    y: i32,
    vs: crate::winlist::VirtualDisplayBounds,
) -> (i32, i32) {
    let vw = vs.width.max(2);
    let vh = vs.height.max(2);
    let nx =
        ((i64::from(x.saturating_sub(vs.x)) * 65_535) / i64::from(vw - 1)).clamp(0, 65_535) as i32;
    let ny =
        ((i64::from(y.saturating_sub(vs.y)) * 65_535) / i64::from(vh - 1)).clamp(0, 65_535) as i32;
    (nx, ny)
}

/// Real Windows input executor supporting `DryRun`, `Guide`, `Background`, and `Drive`.
#[derive(Debug, Default)]
pub struct Win32InputBackend {
    held: Arc<Mutex<HeldState>>,
    target: Mutex<Option<TargetIdentity>>,
    abort_guards: Mutex<DriveAbortGuards>,
}

impl Win32InputBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_target(&self, target: Option<TargetIdentity>) {
        if let Ok(mut g) = self.target.lock() {
            *g = target;
        }
    }

    pub fn set_abort_guards(&self, guards: DriveAbortGuards) {
        if let Ok(mut g) = self.abort_guards.lock() {
            *g = guards;
        }
    }
}

#[cfg(windows)]
impl InputBackend for Win32InputBackend {
    fn execute<'a>(&'a self, mode: Mode, cmd: &'a WireCommand) -> BoxFuture<'a, CommandResult> {
        let id = cmd.id;
        let action_str = cmd.action.clone();
        let element_id = cmd.element.as_ref().map(|e| e.n);
        let ax_only = cmd.ax_only;
        let target = self.target.lock().ok().and_then(|g| *g);
        let held = Arc::clone(&self.held);

        Box::pin(async move {
            match mode {
                Mode::DryRun => CommandResult {
                    id,
                    ok: true,
                    at: None,
                    error: None,
                    via: Some("dry-run-no-input".to_owned()),
                },
                Mode::Guide => CommandResult {
                    id,
                    ok: true,
                    at: None,
                    error: None,
                    via: Some("guide-no-input".to_owned()),
                },
                Mode::Background => {
                    let parsed = match parse_executor_action(&action_str) {
                        Ok(a) => a,
                        Err(e) => {
                            return CommandResult {
                                id,
                                ok: false,
                                at: None,
                                error: Some(e.to_string()),
                                via: Some("win32-postmessage".to_owned()),
                            };
                        }
                    };
                    if let Some(el_id) = element_id {
                        match sys::try_background_uia_pattern(&parsed, target, el_id) {
                            Ok(true) => {
                                return CommandResult {
                                    id,
                                    ok: true,
                                    at: None,
                                    error: None,
                                    via: Some("uia-pattern".to_owned()),
                                };
                            }
                            Ok(false) if !ax_only => {}
                            Ok(false) => {
                                return CommandResult {
                                    id,
                                    ok: false,
                                    at: None,
                                    error: Some(
                                        "ax_only command has no matching UIA pattern".to_owned(),
                                    ),
                                    via: Some("uia-pattern".to_owned()),
                                };
                            }
                            Err(err) if ax_only => {
                                return CommandResult {
                                    id,
                                    ok: false,
                                    at: None,
                                    error: Some(err.to_string()),
                                    via: Some("uia-pattern".to_owned()),
                                };
                            }
                            Err(_) => {}
                        }
                    }
                    match sys::exec_background(&parsed, target) {
                        Ok(via) => CommandResult {
                            id,
                            ok: true,
                            at: None,
                            error: None,
                            via: Some(via.to_owned()),
                        },
                        Err(e) => CommandResult {
                            id,
                            ok: false,
                            at: None,
                            error: Some(e.to_string()),
                            via: Some("win32-postmessage".to_owned()),
                        },
                    }
                }
                Mode::Drive => {
                    let parsed = match parse_executor_action(&action_str) {
                        Ok(a) => a,
                        Err(e) => {
                            return CommandResult {
                                id,
                                ok: false,
                                at: None,
                                error: Some(e.to_string()),
                                via: Some("win32-sendinput".to_owned()),
                            };
                        }
                    };
                    let guards = self
                        .abort_guards
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    match sys::exec_drive(&parsed, &held, &guards) {
                        Ok(via) => CommandResult {
                            id,
                            ok: true,
                            at: None,
                            error: None,
                            via: Some(via.to_owned()),
                        },
                        Err(e) => CommandResult {
                            id,
                            ok: false,
                            at: None,
                            error: Some(e.to_string()),
                            via: Some("win32-sendinput".to_owned()),
                        },
                    }
                }
            }
        })
    }

    fn release_all(&self) -> BoxFuture<'_, Vec<String>> {
        let held = Arc::clone(&self.held);
        Box::pin(async move {
            held.lock()
                .map(|mut g| crate::drive::release_all_win32(&mut g))
                .unwrap_or_default()
        })
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::mem::size_of;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use helldive_protocol::traits::BackendError;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
        MOUSEINPUT, SendInput, VK_CONTROL, VK_MENU, VK_SHIFT, VkKeyScanExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
        GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
        WM_RBUTTONUP,
    };

    use super::{
        DriveAbortGuards, ExecutorAction, TargetIdentity, normalize_virtual_desktop_coord,
    };
    use crate::HELLDIVE_EVENT_TAG;
    use crate::drive::{
        DRIVE_CHAR_PACE_MS, HeldInput, HeldMouseButton, HeldState, check_type_abort,
        decode_vk_key_scan, encode_utf16_units, release_all_win32,
    };
    use crate::uia_com::{UiaBackgroundAction, uia_perform_background_action_checked};
    use crate::winlist::{VirtualDisplayBounds, check_stale_target};

    fn pack_point(x: i32, y: i32) -> LPARAM {
        let lx = (x & 0xFFFF) as u16 as usize;
        let ly = (y & 0xFFFF) as u16 as usize;
        ((ly << 16) | lx) as LPARAM
    }

    fn resolve_target_hwnd(target: Option<TargetIdentity>) -> Result<HWND, BackendError> {
        let Some(expected) = target else {
            // SAFETY: queries active foreground HWND.
            let fg = unsafe { GetForegroundWindow() };
            if fg.is_null() {
                return Err(BackendError {
                    code: "no_target_window".to_owned(),
                    message: "no foreground target window available".to_owned(),
                });
            }
            return Ok(fg);
        };
        if check_stale_target(expected.hwnd, expected.pid, expected.start_time_100ns) {
            return Err(BackendError {
                code: "stale_target".to_owned(),
                message: "target window closed or owner process changed; refusing background input"
                    .to_owned(),
            });
        }
        Ok(expected.hwnd as HWND)
    }

    pub(super) fn try_background_uia_pattern(
        action: &ExecutorAction,
        target: Option<TargetIdentity>,
        el_id: u32,
    ) -> Result<bool, BackendError> {
        let uia_action = match action {
            ExecutorAction::Click { .. } => UiaBackgroundAction::Invoke,
            ExecutorAction::Type { text } => UiaBackgroundAction::SetValue(text.clone()),
            _ => return Ok(false),
        };
        let hwnd = resolve_target_hwnd(target)?;
        let snap = crate::uia_com::Win32UiaComBackend::snapshot_for_hwnd(hwnd as isize)?;
        let Some(el) = snap.elements.iter().find(|e| e.id == el_id) else {
            return Err(BackendError {
                code: "stale_target".to_owned(),
                message: format!("UIA element #{el_id} is no longer present"),
            });
        };
        let el_name = el.name.trim();
        if el_name.is_empty() {
            return Ok(false);
        }
        if let Some(expected) = target {
            uia_perform_background_action_checked(
                hwnd as isize,
                expected.pid,
                expected.start_time_100ns,
                el_name,
                &uia_action,
            )?;
        } else {
            crate::uia_com::uia_perform_background_action(hwnd as isize, el_name, &uia_action)?;
        }
        Ok(true)
    }

    pub(super) fn exec_background(
        action: &ExecutorAction,
        target: Option<TargetIdentity>,
    ) -> Result<&'static str, BackendError> {
        if let ExecutorAction::Wait { ms } = action {
            thread::sleep(Duration::from_millis(*ms));
            return Ok("win32-wait");
        }
        let hwnd = resolve_target_hwnd(target)?;
        match action {
            ExecutorAction::Move { .. } => Ok("win32-postmessage-noop-move"),
            ExecutorAction::Click {
                x,
                y,
                button,
                double,
            } => {
                let lparam = pack_point(x.unwrap_or(0), y.unwrap_or(0));
                let (down, up, wdown) = match button {
                    HeldMouseButton::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, 1usize),
                    HeldMouseButton::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, 2usize),
                    HeldMouseButton::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, 16usize),
                };
                let count = if *double { 2 } else { 1 };
                for _ in 0..count {
                    // SAFETY: `PostMessageW` targets a verified live HWND.
                    if unsafe { PostMessageW(hwnd, down, wdown, lparam) } == 0
                        || unsafe { PostMessageW(hwnd, up, 0, lparam) } == 0
                    {
                        return Err(BackendError {
                            code: "post_message_failed".to_owned(),
                            message: "PostMessageW click failed".to_owned(),
                        });
                    }
                }
                Ok("win32-postmessage")
            }
            ExecutorAction::Scroll { dy, .. } => {
                let wparam = (((*dy as i16) as u16) as WPARAM) << 16;
                if unsafe { PostMessageW(hwnd, WM_MOUSEWHEEL, wparam, 0) } == 0 {
                    return Err(BackendError {
                        code: "post_message_failed".to_owned(),
                        message: "PostMessageW scroll failed".to_owned(),
                    });
                }
                Ok("win32-postmessage")
            }
            ExecutorAction::Type { text } => {
                let target_hwnd = resolve_background_text_hwnd(hwnd);
                for ch in text.chars() {
                    for unit in encode_utf16_units(ch) {
                        if unsafe { PostMessageW(target_hwnd, WM_CHAR, unit as WPARAM, 0) } == 0 {
                            return Err(BackendError {
                                code: "post_message_failed".to_owned(),
                                message: "PostMessageW WM_CHAR failed".to_owned(),
                            });
                        }
                    }
                    thread::sleep(Duration::from_millis(DRIVE_CHAR_PACE_MS));
                }
                Ok("win32-postmessage")
            }
            ExecutorAction::Press { vks } => {
                let target_hwnd = resolve_background_text_hwnd(hwnd);
                for &vk in vks {
                    if unsafe { PostMessageW(target_hwnd, WM_KEYDOWN, vk as WPARAM, 0) } == 0 {
                        return Err(BackendError {
                            code: "post_message_failed".to_owned(),
                            message: "PostMessageW WM_KEYDOWN failed".to_owned(),
                        });
                    }
                }
                for &vk in vks.iter().rev() {
                    let _ = unsafe { PostMessageW(target_hwnd, WM_KEYUP, vk as WPARAM, 0) };
                }
                Ok("win32-postmessage")
            }
            ExecutorAction::Wait { .. } => Ok("win32-wait"),
        }
    }

    fn is_rich_editor_class(name: &str) -> bool {
        name.eq_ignore_ascii_case("RichEditD2DPT")
            || name.eq_ignore_ascii_case("RICHEDIT50W")
            || name.eq_ignore_ascii_case("RichEdit20W")
            || name.eq_ignore_ascii_case("RICHEDIT")
    }

    struct TextChildSearch {
        rich: Option<HWND>,
        plain_edit: Option<HWND>,
    }

    unsafe extern "system" fn enum_visible_text_child(child: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` points to `TextChildSearch` valid for the duration of `EnumChildWindows`.
        let search = unsafe { &mut *(lparam as *mut TextChildSearch) };
        // SAFETY: Win32 visibility and class-name queries on the enumerated child HWND.
        if unsafe { IsWindowVisible(child) } == 0 {
            return 1;
        }
        let mut buf = [0u16; 64];
        let len = unsafe { GetClassNameW(child, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..len as usize]);
            if is_rich_editor_class(&class_name) {
                search.rich = Some(child);
                return 0;
            }
            if search.plain_edit.is_none() && class_name.eq_ignore_ascii_case("Edit") {
                search.plain_edit = Some(child);
            }
        }
        1
    }

    /// Targets the visible inner editor control (preferring Windows 11 Notepad's
    /// active-tab `RichEditD2DPT`/RichEdit over plain `Edit` boxes like Find)
    /// so background `WM_CHAR` / key messages reach the document editor.
    fn resolve_background_text_hwnd(hwnd: HWND) -> HWND {
        let mut search = TextChildSearch {
            rich: None,
            plain_edit: None,
        };
        let ptr = (&mut search as *mut TextChildSearch) as LPARAM;
        // SAFETY: `hwnd` is a verified live window and `search` outlives the synchronous call.
        unsafe {
            EnumChildWindows(hwnd, Some(enum_visible_text_child), ptr);
        }
        search.rich.or(search.plain_edit).unwrap_or(hwnd)
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), BackendError> {
        if inputs.is_empty() {
            return Ok(());
        }
        // SAFETY: `inputs` is a contiguous initialized array of `INPUT`.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent as usize != inputs.len() {
            return Err(BackendError {
                code: "send_input_failed".to_owned(),
                message: "SendInput did not inject all events (UIPI or locked desktop)".to_owned(),
            });
        }
        Ok(())
    }

    fn mouse_move_abs(x: i32, y: i32) -> INPUT {
        let vs = VirtualDisplayBounds {
            x: unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) },
            y: unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) },
            width: unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) },
            height: unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) },
        };
        let (nx, ny) = normalize_virtual_desktop_coord(x, y, vs);
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: nx,
                    dy: ny,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: HELLDIVE_EVENT_TAG,
                },
            },
        }
    }

    fn key_input(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: HELLDIVE_EVENT_TAG,
                },
            },
        }
    }

    fn unicode_input(unit: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: HELLDIVE_EVENT_TAG,
                },
            },
        }
    }

    pub(super) fn exec_drive(
        action: &ExecutorAction,
        held: &Arc<Mutex<HeldState>>,
        guards: &DriveAbortGuards,
    ) -> Result<&'static str, BackendError> {
        match action {
            ExecutorAction::Wait { ms } => {
                thread::sleep(Duration::from_millis(*ms));
                Ok("win32-wait")
            }
            ExecutorAction::Move { x, y } => {
                send_inputs(&[mouse_move_abs(*x, *y)])?;
                Ok("win32-sendinput")
            }
            ExecutorAction::Click {
                x,
                y,
                button,
                double,
            } => {
                if let (Some(cx), Some(cy)) = (x, y) {
                    send_inputs(&[mouse_move_abs(*cx, *cy)])?;
                }
                let (down, up) = match button {
                    HeldMouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                    HeldMouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                    HeldMouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
                };
                let count = if *double { 2 } else { 1 };
                for _ in 0..count {
                    let down_res = send_inputs(&[INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT {
                                dx: 0,
                                dy: 0,
                                mouseData: 0,
                                dwFlags: down,
                                time: 0,
                                dwExtraInfo: HELLDIVE_EVENT_TAG,
                            },
                        },
                    }]);
                    down_res?;
                    if let Ok(mut g) = held.lock() {
                        g.press(HeldInput::Mouse(*button));
                    }
                    let up_res = send_inputs(&[INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT {
                                dx: 0,
                                dy: 0,
                                mouseData: 0,
                                dwFlags: up,
                                time: 0,
                                dwExtraInfo: HELLDIVE_EVENT_TAG,
                            },
                        },
                    }]);
                    if up_res.is_ok()
                        && let Ok(mut g) = held.lock()
                    {
                        g.release(HeldInput::Mouse(*button));
                    }
                    up_res?;
                }
                Ok("win32-sendinput")
            }
            ExecutorAction::Scroll { dy, .. } => {
                send_inputs(&[INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: *dy as u32,
                            dwFlags: MOUSEEVENTF_WHEEL,
                            time: 0,
                            dwExtraInfo: HELLDIVE_EVENT_TAG,
                        },
                    },
                }])?;
                Ok("win32-sendinput")
            }
            ExecutorAction::Type { text } => {
                // SAFETY: reads active foreground window and its keyboard layout (HKL).
                let fg = unsafe { GetForegroundWindow() };
                let fg_tid = if fg.is_null() {
                    0
                } else {
                    unsafe { GetWindowThreadProcessId(fg, std::ptr::null_mut()) }
                };
                let hkl = unsafe { GetKeyboardLayout(fg_tid) };

                for ch in text.chars() {
                    let hooks_alive = guards
                        .hooks_alive
                        .as_ref()
                        .is_none_or(|f| f.load(Ordering::Acquire));
                    let interrupted = guards
                        .user_interrupted
                        .as_ref()
                        .is_some_and(|f| f.load(Ordering::Acquire));
                    let focus_ok = guards.require_foreground_hwnd.is_none_or(|req_hwnd| {
                        // SAFETY: pure read-only foreground HWND check.
                        unsafe { GetForegroundWindow() as isize == req_hwnd }
                    });
                    if let Some(reason) = check_type_abort(hooks_alive, interrupted, focus_ok) {
                        if let Ok(mut g) = held.lock() {
                            let _ = release_all_win32(&mut g);
                        }
                        return Err(BackendError {
                            code: "drive_type_aborted".to_owned(),
                            message: reason.message().to_owned(),
                        });
                    }

                    let mapped = if ch.is_ascii() && !matches!(ch, '\n' | '\r' | '\t') {
                        // SAFETY: queries virtual-key mapping for the foreground HKL.
                        let packed = unsafe { VkKeyScanExW(ch as u16, hkl) };
                        decode_vk_key_scan(packed)
                    } else {
                        None
                    };

                    if let Some(scan) = mapped {
                        let mut seq_vks = Vec::with_capacity(4);
                        if scan.ctrl {
                            seq_vks.push(VK_CONTROL);
                        }
                        if scan.alt {
                            seq_vks.push(VK_MENU);
                        }
                        if scan.shift {
                            seq_vks.push(VK_SHIFT);
                        }
                        seq_vks.push(u16::from(scan.vk));
                        for vk in seq_vks {
                            if let Ok(mut g) = held.lock() {
                                g.press(HeldInput::Key(vk));
                            }
                            if let Err(err) = send_inputs(&[key_input(vk, false)]) {
                                if let Ok(mut g) = held.lock() {
                                    let _ = release_all_win32(&mut g);
                                }
                                return Err(err);
                            }
                        }
                        if let Ok(mut g) = held.lock() {
                            let _ = release_all_win32(&mut g);
                        }
                    } else {
                        for unit in encode_utf16_units(ch) {
                            send_inputs(&[unicode_input(unit, false), unicode_input(unit, true)])?;
                        }
                    }
                    thread::sleep(Duration::from_millis(DRIVE_CHAR_PACE_MS));
                }
                Ok("win32-sendinput")
            }
            ExecutorAction::Press { vks } => {
                for &vk in vks {
                    if let Ok(mut g) = held.lock() {
                        g.press(HeldInput::Key(vk));
                    }
                    if let Err(err) = send_inputs(&[key_input(vk, false)]) {
                        if let Ok(mut g) = held.lock() {
                            let _ = release_all_win32(&mut g);
                        }
                        return Err(err);
                    }
                }
                if let Ok(mut g) = held.lock() {
                    let _ = release_all_win32(&mut g);
                }
                Ok("win32-sendinput")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use helldive_protocol::commands::WireCommand;
    use helldive_protocol::session::Mode;
    use helldive_protocol::traits::InputBackend;

    use super::{ExecutorAction, Win32InputBackend, parse_executor_action, parse_key_chord};
    use crate::drive::HeldMouseButton;

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediately ready future"),
        }
    }

    #[test]
    fn parses_actions_chords_and_rejects_bad_inputs() {
        assert_eq!(
            parse_executor_action("move 100 250").unwrap(),
            ExecutorAction::Move { x: 100, y: 250 }
        );
        assert_eq!(
            parse_executor_action("right-click 40, 80").unwrap(),
            ExecutorAction::Click {
                x: Some(40),
                y: Some(80),
                button: HeldMouseButton::Right,
                double: false,
            }
        );
        assert_eq!(
            parse_executor_action("scroll down 240").unwrap(),
            ExecutorAction::Scroll { dx: 0, dy: -240 }
        );
        assert_eq!(
            parse_executor_action(r#"type "hello\nworld""#).unwrap(),
            ExecutorAction::Type {
                text: "hello\nworld".to_owned()
            }
        );
        assert_eq!(
            parse_key_chord("ctrl+shift+s").unwrap(),
            vec![0x11, 0x10, 0x53]
        );
        assert!(parse_executor_action("type \"bad\0text\"").is_err());
        assert!(parse_executor_action("bogus 1 2").is_err());
        assert!(parse_key_chord("ctrl+").is_err());
    }

    #[test]
    fn dry_run_and_guide_never_emit_win32_input() {
        let backend = Win32InputBackend::new();
        let cmd = WireCommand {
            id: 42,
            action: "click 10 10".to_owned(),
            frame_seq: None,
            mode: Some(Mode::DryRun),
            element: None,
            ax_only: false,
            confirmed: false,
            image: None,
        };
        let dry = block_on_ready(backend.execute(Mode::DryRun, &cmd));
        assert!(dry.ok);
        assert_eq!(dry.via.as_deref(), Some("dry-run-no-input"));

        let guide = block_on_ready(backend.execute(Mode::Guide, &cmd));
        assert!(guide.ok);
        assert_eq!(guide.via.as_deref(), Some("guide-no-input"));
    }

    #[test]
    fn normalizes_negative_origin_and_mixed_dpi_virtual_desktop_coords() {
        use super::normalize_virtual_desktop_coord;
        use crate::winlist::VirtualDisplayBounds;

        // Secondary 1920x1080 left monitor + primary 3840x2160 monitor.
        let vs = VirtualDisplayBounds {
            x: -1920,
            y: -180,
            width: 5760,
            height: 2340,
        };
        assert_eq!(normalize_virtual_desktop_coord(-1920, -180, vs), (0, 0));
        assert_eq!(
            normalize_virtual_desktop_coord(3839, 2159, vs),
            (65_535, 65_535)
        );
        // Out-of-bounds values clamp strictly inside [0, 65_535].
        assert_eq!(
            normalize_virtual_desktop_coord(-9999, 9999, vs),
            (0, 65_535)
        );
        // Primary monitor origin maps to its fractional desktop slot, never negative.
        let (px, py) = normalize_virtual_desktop_coord(0, 0, vs);
        assert!(px > 20_000 && px < 25_000);
        assert!(py > 4_000 && py < 6_000);
    }
}
