//! Paced Windows Drive-mode input helpers (`SendInput` tagged with
//! [`crate::HELLDIVE_EVENT_TAG`]) and reverse-order held-input cleanup.
//!
//! Safety guarantees:
//! - Enforces `DRIVE_MAX_TYPE_CHARS` (`1_000`) and rejects NUL bytes before
//!   emitting any keystroke.
//! - Uses `DRIVE_CHAR_PACE_MS` (`15 ms` per character) between synthetic
//!   Unicode keystrokes so apps never drop characters or choke on input bursts.
//! - Tracks held virtual keys and mouse buttons in [`HeldState`] and releases
//!   them in reverse order on stop/abort/error.

use std::collections::HashSet;

use helldive_protocol::traits::BackendError;

/// Default pacing delay between characters in Drive mode (ms).
pub const DRIVE_CHAR_PACE_MS: u64 = 15;

/// Hard cap on characters typed by a single Drive-mode action.
pub const DRIVE_MAX_TYPE_CHARS: usize = 1_000;

/// Mouse buttons tracked for reverse-order release cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldMouseButton {
    Left,
    Right,
    Middle,
}

impl HeldMouseButton {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "mouse:left",
            Self::Right => "mouse:right",
            Self::Middle => "mouse:middle",
        }
    }
}

/// One item held down during Drive-mode execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldInput {
    Key(u16),
    Mouse(HeldMouseButton),
}

impl HeldInput {
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Key(vk) => format!("vk:0x{vk:02X}"),
            Self::Mouse(btn) => btn.label().to_owned(),
        }
    }
}

/// Tracks currently held keys and mouse buttons for deterministic reverse-order
/// release on cancel or `Esc×2`.
#[derive(Debug, Default)]
pub struct HeldState {
    order: Vec<HeldInput>,
    active: HashSet<HeldInput>,
}

impl HeldState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn press(&mut self, item: HeldInput) {
        if self.active.insert(item) {
            self.order.push(item);
        }
    }

    pub fn release(&mut self, item: HeldInput) -> bool {
        if self.active.remove(&item) {
            self.order.retain(|x| *x != item);
            return true;
        }
        false
    }

    /// Drains all held inputs in **reverse press order** (LIFO).
    pub fn drain_reverse(&mut self) -> Vec<HeldInput> {
        self.active.clear();
        self.order.drain(..).rev().collect()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// Validates a Drive-mode `type` payload before sending any keystroke.
pub fn validate_drive_type_text(text: &str) -> Result<(), BackendError> {
    if text.contains('\0') {
        return Err(BackendError {
            code: "invalid_type_text".to_owned(),
            message: "type text must not contain NUL characters".to_owned(),
        });
    }
    if text.chars().count() > DRIVE_MAX_TYPE_CHARS {
        return Err(BackendError {
            code: "type_too_long".to_owned(),
            message: format!("type text exceeds {DRIVE_MAX_TYPE_CHARS} characters"),
        });
    }
    Ok(())
}

/// Reason a paced Drive-mode typing sequence must abort immediately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeAbortReason {
    HookInactive,
    UserInterrupted,
    TargetLostFocus,
}

impl TypeAbortReason {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::HookInactive => "aborted typing because low-level safety hooks stopped",
            Self::UserInterrupted => "aborted typing because user input/stop was detected",
            Self::TargetLostFocus => "aborted typing because Private target window lost focus",
        }
    }
}

/// Evaluates pre-character Drive-mode safety guards before typing each character.
#[must_use]
pub const fn check_type_abort(
    hooks_alive: bool,
    user_interrupted: bool,
    focus_matches: bool,
) -> Option<TypeAbortReason> {
    if !hooks_alive {
        return Some(TypeAbortReason::HookInactive);
    }
    if user_interrupted {
        return Some(TypeAbortReason::UserInterrupted);
    }
    if !focus_matches {
        return Some(TypeAbortReason::TargetLostFocus);
    }
    None
}

/// Decoded virtual key + modifiers from Win32 `VkKeyScanExW`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyScan {
    pub vk: u8,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// Decodes the packed `(shift_state << 8) | vk` return value of `VkKeyScanExW`.
/// Returns `None` when the character is unmapped (`-1`) or has an unknown state bit.
#[must_use]
pub const fn decode_vk_key_scan(packed: i16) -> Option<KeyScan> {
    if packed == -1 {
        return None;
    }
    let raw = packed as u16;
    let vk = (raw & 0xFF) as u8;
    let state = (raw >> 8) as u8;
    if vk == 0 || (state & !0x07) != 0 {
        return None;
    }
    Some(KeyScan {
        vk,
        shift: (state & 0x01) != 0,
        ctrl: (state & 0x02) != 0,
        alt: (state & 0x04) != 0,
    })
}

/// Encodes one Unicode scalar value into UTF-16 code units (handles BMP and
/// surrogate pairs for emoji / non-BMP characters).
#[must_use]
pub fn encode_utf16_units(ch: char) -> Vec<u16> {
    let mut buf = [0u16; 2];
    ch.encode_utf16(&mut buf).to_vec()
}

/// Releases all inputs recorded in `held` via Win32 `SendInput`, tagged with
/// [`crate::HELLDIVE_EVENT_TAG`], returning labels of released items.
#[cfg(windows)]
pub fn release_all_win32(held: &mut HeldState) -> Vec<String> {
    sys::release_all_impl(held)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::mem::size_of;

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, SendInput,
    };

    use super::{HeldInput, HeldMouseButton, HeldState};
    use crate::HELLDIVE_EVENT_TAG;

    fn key_up_input(vk: u16) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: HELLDIVE_EVENT_TAG,
                },
            },
        }
    }

    fn mouse_up_input(btn: HeldMouseButton) -> INPUT {
        let flags = match btn {
            HeldMouseButton::Left => MOUSEEVENTF_LEFTUP,
            HeldMouseButton::Right => MOUSEEVENTF_RIGHTUP,
            HeldMouseButton::Middle => MOUSEEVENTF_MIDDLEUP,
        };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: HELLDIVE_EVENT_TAG,
                },
            },
        }
    }

    pub(super) fn release_all_impl(held: &mut HeldState) -> Vec<String> {
        let items = held.drain_reverse();
        if items.is_empty() {
            return Vec::new();
        }
        let inputs: Vec<INPUT> = items
            .iter()
            .map(|item| match *item {
                HeldInput::Key(vk) => key_up_input(vk),
                HeldInput::Mouse(btn) => mouse_up_input(btn),
            })
            .collect();
        let labels = items.into_iter().map(HeldInput::label).collect();
        // SAFETY: `inputs` is a contiguous initialized array of `INPUT`.
        unsafe {
            let _ = SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
        labels
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DRIVE_MAX_TYPE_CHARS, HeldInput, HeldMouseButton, HeldState, encode_utf16_units,
        validate_drive_type_text,
    };

    #[test]
    fn held_state_dedupes_and_releases_in_reverse_order() {
        let mut h = HeldState::new();
        h.press(HeldInput::Key(0x11)); // Ctrl
        h.press(HeldInput::Key(0x10)); // Shift
        h.press(HeldInput::Key(0x11)); // duplicate ignored
        h.press(HeldInput::Mouse(HeldMouseButton::Left));

        let drained = h.drain_reverse();
        assert_eq!(
            drained,
            vec![
                HeldInput::Mouse(HeldMouseButton::Left),
                HeldInput::Key(0x10),
                HeldInput::Key(0x11),
            ]
        );
        assert!(h.is_empty());
        assert!(h.drain_reverse().is_empty());
    }

    #[test]
    fn validates_type_text_and_encodes_surrogate_pairs() {
        assert!(validate_drive_type_text("hello world").is_ok());
        assert!(validate_drive_type_text("a\0b").is_err());
        assert!(validate_drive_type_text(&"x".repeat(DRIVE_MAX_TYPE_CHARS)).is_ok());
        assert!(validate_drive_type_text(&"x".repeat(DRIVE_MAX_TYPE_CHARS + 1)).is_err());

        assert_eq!(encode_utf16_units('A'), vec![0x0041]);
        assert_eq!(encode_utf16_units('😀').len(), 2);
    }

    #[test]
    fn checks_per_char_abort_and_decodes_vk_key_scan() {
        use super::{KeyScan, TypeAbortReason, check_type_abort, decode_vk_key_scan};

        assert_eq!(check_type_abort(true, false, true), None);
        assert_eq!(
            check_type_abort(false, false, true),
            Some(TypeAbortReason::HookInactive)
        );
        assert_eq!(
            check_type_abort(true, true, true),
            Some(TypeAbortReason::UserInterrupted)
        );
        assert_eq!(
            check_type_abort(true, false, false),
            Some(TypeAbortReason::TargetLostFocus)
        );

        assert_eq!(decode_vk_key_scan(-1), None);
        assert_eq!(decode_vk_key_scan(0), None);
        assert_eq!(
            decode_vk_key_scan(0x0141), // Shift + 'A'
            Some(KeyScan {
                vk: 0x41,
                shift: true,
                ctrl: false,
                alt: false,
            })
        );
        assert_eq!(decode_vk_key_scan(0x0841), None); // unknown Hankaku/modifier bit
    }
}
