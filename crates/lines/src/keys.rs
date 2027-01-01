use std::fmt;

use crate::parser::MAX_CHORD_KEYS;

/// Normalized Windows key token paired with its Win32 virtual-key (`VK_*`) code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedKey {
    pub canonical: &'static str,
    pub vk: u16,
    pub is_modifier: bool,
}

/// Errors produced when parsing a key name or key chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    EmptyChord,
    TooManyKeys { max_keys: usize },
    EmptyKey,
    UnknownKey,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyChord => write!(f, "key chord is empty"),
            Self::TooManyKeys { max_keys } => {
                write!(f, "key chord exceeds limit of {max_keys} keys")
            }
            Self::EmptyKey => write!(f, "key chord contains an empty key token"),
            Self::UnknownKey => write!(f, "unknown Windows key name"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Parses a `+`-separated key chord (e.g., `ctrl+shift+t`, `cmd+c`, `alt+left`).
///
/// Safety rule: `cmd` / `command` always map to Windows `Ctrl` (`0x11`), never
/// `Win`. Only explicit `win`, `super`, or `meta` map to `VK_LWIN` (`0x5B`).
pub fn parse_key_chord(chord: &str) -> Result<Vec<MappedKey>, KeyError> {
    let trimmed = chord.trim();
    if trimmed.is_empty() {
        return Err(KeyError::EmptyChord);
    }

    let mut keys = Vec::new();
    for part in trimmed.split('+') {
        if part.is_empty() {
            return Err(KeyError::EmptyKey);
        }
        keys.push(parse_single_key(part)?);
        if keys.len() > MAX_CHORD_KEYS {
            return Err(KeyError::TooManyKeys {
                max_keys: MAX_CHORD_KEYS,
            });
        }
    }

    Ok(keys)
}

/// Maps a single key name or alias to its canonical label and Win32 `VK_*` code.
///
/// `cmd` / `command` map to `ctrl` (`0x11`), never `win`.
pub fn parse_single_key(raw: &str) -> Result<MappedKey, KeyError> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err(KeyError::EmptyKey);
    }

    if lower.len() == 1 {
        let byte = lower.as_bytes()[0];
        if byte.is_ascii_lowercase() {
            let idx = (byte - b'a') as usize;
            return Ok(MappedKey {
                canonical: LOWER_ALPHA[idx],
                vk: u16::from(byte - b'a' + b'A'),
                is_modifier: false,
            });
        }
        if byte.is_ascii_digit() {
            let idx = (byte - b'0') as usize;
            return Ok(MappedKey {
                canonical: DIGITS[idx],
                vk: u16::from(byte),
                is_modifier: false,
            });
        }
    }

    // Standard Win32 virtual-key codes (WinUser.h).
    let (canonical, vk, is_modifier) = match lower.as_str() {
        // Modifiers (`cmd`/`command` intentionally map to Ctrl on Windows).
        "ctrl" | "control" | "ctl" | "cmd" | "command" => ("ctrl", 0x11, true),
        "lctrl" | "leftctrl" | "lcontrol" => ("lctrl", 0xA2, true),
        "rctrl" | "rightctrl" | "rcontrol" => ("rctrl", 0xA3, true),
        "shift" => ("shift", 0x10, true),
        "lshift" | "leftshift" => ("lshift", 0xA0, true),
        "rshift" | "rightshift" => ("rshift", 0xA1, true),
        "alt" | "menu" | "option" | "opt" => ("alt", 0x12, true),
        "lalt" | "leftalt" | "lmenu" => ("lalt", 0xA4, true),
        "ralt" | "rightalt" | "rmenu" | "altgr" => ("ralt", 0xA5, true),
        "win" | "lwin" | "leftwin" | "super" | "meta" | "windows" => ("win", 0x5B, true),
        "rwin" | "rightwin" => ("rwin", 0x5C, true),

        // Core editing and navigation.
        "enter" | "return" | "ret" | "numpadenter" => ("enter", 0x0D, false),
        "esc" | "escape" => ("esc", 0x1B, false),
        "space" | "spacebar" => ("space", 0x20, false),
        "tab" => ("tab", 0x09, false),
        "backspace" | "bksp" | "bs" => ("backspace", 0x08, false),
        "delete" | "del" => ("delete", 0x2E, false),
        "insert" | "ins" => ("insert", 0x2D, false),
        "home" => ("home", 0x24, false),
        "end" => ("end", 0x23, false),
        "pageup" | "pgup" | "page_up" => ("pageup", 0x21, false),
        "pagedown" | "pgdn" | "page_down" => ("pagedown", 0x22, false),
        "left" | "arrowleft" => ("left", 0x25, false),
        "up" | "arrowup" => ("up", 0x26, false),
        "right" | "arrowright" => ("right", 0x27, false),
        "down" | "arrowdown" => ("down", 0x28, false),
        "capslock" | "caps" => ("capslock", 0x14, false),
        "numlock" => ("numlock", 0x90, false),
        "scrolllock" => ("scrolllock", 0x91, false),
        "printscreen" | "prtsc" | "prtscn" | "snapshot" => ("printscreen", 0x2C, false),
        "pause" | "break" => ("pause", 0x13, false),
        "apps" | "contextmenu" | "context_menu" => ("apps", 0x5D, false),

        // Function keys F1-F24.
        "f1" => ("f1", 0x70, false),
        "f2" => ("f2", 0x71, false),
        "f3" => ("f3", 0x72, false),
        "f4" => ("f4", 0x73, false),
        "f5" => ("f5", 0x74, false),
        "f6" => ("f6", 0x75, false),
        "f7" => ("f7", 0x76, false),
        "f8" => ("f8", 0x77, false),
        "f9" => ("f9", 0x78, false),
        "f10" => ("f10", 0x79, false),
        "f11" => ("f11", 0x7A, false),
        "f12" => ("f12", 0x7B, false),
        "f13" => ("f13", 0x7C, false),
        "f14" => ("f14", 0x7D, false),
        "f15" => ("f15", 0x7E, false),
        "f16" => ("f16", 0x7F, false),
        "f17" => ("f17", 0x80, false),
        "f18" => ("f18", 0x81, false),
        "f19" => ("f19", 0x82, false),
        "f20" => ("f20", 0x83, false),
        "f21" => ("f21", 0x84, false),
        "f22" => ("f22", 0x85, false),
        "f23" => ("f23", 0x86, false),
        "f24" => ("f24", 0x87, false),

        // Numpad keys.
        "numpad0" | "num0" => ("numpad0", 0x60, false),
        "numpad1" | "num1" => ("numpad1", 0x61, false),
        "numpad2" | "num2" => ("numpad2", 0x62, false),
        "numpad3" | "num3" => ("numpad3", 0x63, false),
        "numpad4" | "num4" => ("numpad4", 0x64, false),
        "numpad5" | "num5" => ("numpad5", 0x65, false),
        "numpad6" | "num6" => ("numpad6", 0x66, false),
        "numpad7" | "num7" => ("numpad7", 0x67, false),
        "numpad8" | "num8" => ("numpad8", 0x68, false),
        "numpad9" | "num9" => ("numpad9", 0x69, false),
        "multiply" | "numpad_multiply" => ("multiply", 0x6A, false),
        "add" | "numpad_add" => ("add", 0x6B, false),
        "separator" => ("separator", 0x6C, false),
        "subtract" | "numpad_subtract" => ("subtract", 0x6D, false),
        "decimal" | "numpad_decimal" => ("decimal", 0x6E, false),
        "divide" | "numpad_divide" => ("divide", 0x6F, false),

        // Media keys.
        "volume_mute" | "mute" | "volumemute" => ("volume_mute", 0xAD, false),
        "volume_down" | "volumedown" => ("volume_down", 0xAE, false),
        "volume_up" | "volumeup" => ("volume_up", 0xAF, false),
        "media_next" | "medianext" | "nexttrack" => ("media_next", 0xB0, false),
        "media_prev" | "mediaprev" | "prevtrack" => ("media_prev", 0xB1, false),
        "media_stop" | "mediastop" => ("media_stop", 0xB2, false),
        "media_play_pause" | "playpause" | "mediaplaypause" => ("media_play_pause", 0xB3, false),

        // OEM punctuation (US layout VK codes).
        "=" | "equal" | "equals" | "plus" => ("=", 0xBB, false),
        "," | "comma" => (",", 0xBC, false),
        "-" | "minus" | "hyphen" => ("-", 0xBD, false),
        "." | "period" | "dot" => (".", 0xBE, false),
        ";" | "semicolon" => (";", 0xBA, false),
        "/" | "slash" => ("/", 0xBF, false),
        "`" | "backtick" | "grave" => ("`", 0xC0, false),
        "[" | "lbracket" => ("[", 0xDB, false),
        "\\" | "backslash" => ("\\", 0xDC, false),
        "]" | "rbracket" => ("]", 0xDD, false),
        "'" | "quote" | "apostrophe" => ("'", 0xDE, false),

        _ => return Err(KeyError::UnknownKey),
    };

    Ok(MappedKey {
        canonical,
        vk,
        is_modifier,
    })
}

const LOWER_ALPHA: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

#[cfg(test)]
mod tests {
    use super::{KeyError, parse_key_chord, parse_single_key};
    use crate::parser::MAX_CHORD_KEYS;

    #[test]
    fn cmd_maps_to_ctrl_never_win() {
        let cmd = parse_single_key("cmd").expect("cmd alias");
        assert_eq!(cmd.canonical, "ctrl");
        assert_eq!(cmd.vk, 0x11);
        assert!(cmd.is_modifier);

        let command = parse_single_key("Command").expect("command alias");
        assert_eq!(command.canonical, "ctrl");
        assert_eq!(command.vk, 0x11);

        for alias in ["win", "super", "meta"] {
            let win = parse_single_key(alias).expect("win alias");
            assert_eq!(win.canonical, "win");
            assert_eq!(win.vk, 0x5B);
        }
    }

    #[test]
    fn maps_function_numpad_media_and_navigation_keys() {
        assert_eq!(parse_single_key("f1").expect("f1").vk, 0x70);
        assert_eq!(parse_single_key("f24").expect("f24").vk, 0x87);
        assert_eq!(parse_single_key("return").expect("return").vk, 0x0D);
        assert_eq!(parse_single_key("esc").expect("esc").vk, 0x1B);
        assert_eq!(parse_single_key("menu").expect("menu").vk, 0x12);
        assert_eq!(parse_single_key("numpad7").expect("numpad7").vk, 0x67);
        assert_eq!(
            parse_single_key("media_play_pause").expect("playpause").vk,
            0xB3
        );
        assert_eq!(parse_single_key("=").expect("equal").vk, 0xBB);
        assert_eq!(parse_single_key("-").expect("minus").vk, 0xBD);
    }

    #[test]
    fn parses_chords_and_rejects_invalid_tokens() {
        let chord = parse_key_chord("cmd+Shift+T").expect("valid chord");
        assert_eq!(chord.len(), 3);
        assert_eq!(chord[0].canonical, "ctrl");
        assert_eq!(chord[1].canonical, "shift");
        assert_eq!(chord[2].canonical, "t");
        assert_eq!(chord[2].vk, 0x54);

        assert_eq!(parse_key_chord(""), Err(KeyError::EmptyChord));
        assert_eq!(parse_key_chord("ctrl+"), Err(KeyError::EmptyKey));
        assert_eq!(parse_key_chord("ctrl+hyper"), Err(KeyError::UnknownKey));

        let too_many = ["a"; MAX_CHORD_KEYS + 1].join("+");
        assert_eq!(
            parse_key_chord(&too_many),
            Err(KeyError::TooManyKeys {
                max_keys: MAX_CHORD_KEYS,
            })
        );
    }
}
