use std::fmt;

use serde::{Deserialize, Serialize};

use crate::session::Mode;

/// User or on-device speech text submitted to the brain (`input.text.append`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputTextAppend {
    pub text: String,
    #[serde(default)]
    pub replay: bool,
    #[serde(default)]
    pub routine_only: bool,
    #[serde(default)]
    pub spoken: bool,
}

impl InputTextAppend {
    /// Returns `false` for mutually exclusive flags (`spoken` cannot be
    /// combined with `replay` or `routine_only`).
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !(self.spoken && (self.replay || self.routine_only))
    }
}

/// Optional reference to an accessibility element in a named table (`#N`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementRef {
    pub table: String,
    pub n: u32,
}

/// One validated command sent from the brain to a client (`computer.commands`).
///
/// Custom [`fmt::Debug`] redacts `type` / `write` payloads and base64 image
/// blobs so secrets and large screenshots never leak into logs or panics.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireCommand {
    pub id: u32,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_seq: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<ElementRef>,
    #[serde(default)]
    pub ax_only: bool,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

impl fmt::Debug for WireCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_action = redact_action(&self.action);
        let redacted_image = self
            .image
            .as_deref()
            .map(|b64| format!("[base64 {} bytes]", b64.len()));
        f.debug_struct("WireCommand")
            .field("id", &self.id)
            .field("action", &redacted_action)
            .field("frame_seq", &self.frame_seq)
            .field("mode", &self.mode)
            .field("element", &self.element)
            .field("ax_only", &self.ax_only)
            .field("confirmed", &self.confirmed)
            .field("image", &redacted_image)
            .finish()
    }
}

fn redact_action(action: &str) -> &str {
    let stripped = action.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    let verb = stripped
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if verb == "type" || verb == "write" {
        "[redacted type action]"
    } else {
        action
    }
}

/// Batch of commands dispatched from the brain to a client (`computer.commands`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComputerCommands {
    pub commands: Vec<WireCommand>,
}

/// Execution outcome for a single command (`computer.command.results`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    pub id: u32,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// Batch of command outcomes reported back to the brain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResults {
    pub results: Vec<CommandResult>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{BrainEvent, ClientEvent};

    #[test]
    fn input_text_append_round_trips_and_validates_flags() {
        let json = r#"{"type":"input.text.append","data":{"text":"scroll down"}}"#;
        let event: ClientEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<ClientEvent>(&text).unwrap(), event);

        let valid = InputTextAppend {
            text: "open notepad".to_owned(),
            replay: false,
            routine_only: false,
            spoken: true,
        };
        assert!(valid.is_valid());

        let invalid_replay = InputTextAppend {
            replay: true,
            ..valid.clone()
        };
        assert!(!invalid_replay.is_valid());

        let invalid_routine = InputTextAppend {
            routine_only: true,
            ..valid
        };
        assert!(!invalid_routine.is_valid());
    }

    #[test]
    fn computer_commands_round_trips_and_omits_none_fields() {
        let json = r#"{"type":"computer.commands","data":{"commands":[{"id":1,"action":"press #2","frame_seq":18,"mode":"background","element":{"table":"t1","n":2}}]}}"#;
        let event: BrainEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert!(!text.contains("\"image\""));
        assert_eq!(serde_json::from_str::<BrainEvent>(&text).unwrap(), event);
    }

    #[test]
    fn command_results_round_trips_and_omits_none_fields() {
        let json = r#"{"type":"computer.command.results","data":{"results":[{"id":1,"ok":true,"at":1.25,"via":"uia-invoke"}]}}"#;
        let event: ClientEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert!(!text.contains("\"error\""));
        assert_eq!(serde_json::from_str::<ClientEvent>(&text).unwrap(), event);
    }

    #[test]
    fn wire_command_debug_redacts_typed_text_and_images() {
        let secret = "super-secret-password-9876";
        let cmd = WireCommand {
            id: 7,
            action: format!("type \"{secret}\""),
            frame_seq: Some(3),
            mode: Some(Mode::Background),
            element: None,
            ax_only: false,
            confirmed: true,
            image: Some("iVBORw0KGgo=".to_owned()),
        };
        let dbg = format!("{cmd:?}");
        assert!(!dbg.contains(secret), "secret leaked in Debug: {dbg}");
        assert!(
            !dbg.contains("iVBORw0KGgo="),
            "image leaked in Debug: {dbg}"
        );
        assert!(dbg.contains("[redacted type action]"));
        assert!(dbg.contains("[base64 12 bytes]"));
    }

    #[test]
    fn command_structs_reject_unknown_fields() {
        let bad_input = r#"{"type":"input.text.append","data":{"text":"hi","bogus":1}}"#;
        assert!(serde_json::from_str::<ClientEvent>(bad_input).is_err());

        let bad_cmd = r#"{"type":"computer.commands","data":{"commands":[{"id":1,"action":"click 1 2","bogus":true}]}}"#;
        assert!(serde_json::from_str::<BrainEvent>(bad_cmd).is_err());

        let bad_res = r#"{"type":"computer.command.results","data":{"results":[{"id":1,"ok":true,"bogus":"x"}]}}"#;
        assert!(serde_json::from_str::<ClientEvent>(bad_res).is_err());
    }
}
