use serde::{Deserialize, Serialize};

use crate::commands::{CommandResults, ComputerCommands, InputTextAppend};

/// Scope of screen capture for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capture {
    #[default]
    Screen,
    App,
}

/// Execution mode for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    DryRun,
    Background,
    Drive,
    Guide,
}

/// Monitor geometry reported by the client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayInfo {
    pub id: u32,
    pub width_pt: f64,
    pub height_pt: f64,
    pub scale: f64,
    pub origin: [f64; 2],
}

/// Envelope wrapper carrying optional metadata alongside an event payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<E> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<f64>,
    #[serde(flatten)]
    pub event: E,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCreate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default)]
    pub capture: Capture,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<Mode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<DisplayInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_app: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmations: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_notes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_consent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_nonce: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCreated {
    pub session: String,
    pub brain: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt: Option<String>,
    #[serde(default)]
    pub routines: bool,
    #[serde(default)]
    pub voice_local: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ClientEvent {
    #[serde(rename = "session.create")]
    SessionCreate(SessionCreate),
    #[serde(rename = "input.text.append")]
    InputTextAppend(InputTextAppend),
    #[serde(rename = "computer.command.results")]
    CommandResults(CommandResults),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BrainEvent {
    #[serde(rename = "session.created")]
    SessionCreated(SessionCreated),
    #[serde(rename = "computer.commands")]
    ComputerCommands(ComputerCommands),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_create_round_trips() {
        let json = r#"{"type":"session.create","data":{"capture":"screen","mode":"background","confirmations":true}}"#;
        let event: ClientEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<ClientEvent>(&text).unwrap(), event);
        assert!(text.contains(r#""data":{"#));
    }

    #[test]
    fn session_created_round_trips() {
        let json = r#"{"type":"session.created","data":{"session":"s_1","brain":"helldive/0.1.0","provider":"openai:gpt-5","decider":"local","stt":"off","routines":false,"voice_local":false}}"#;
        let event: BrainEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<BrainEvent>(&text).unwrap(), event);
    }

    #[test]
    fn envelope_metadata_round_trips() {
        let json = r#"{"id":"req_1","session":"s_1","ts":12.5,"type":"session.create","data":{"capture":"app"}}"#;
        let env: Envelope<ClientEvent> = serde_json::from_str(json).unwrap();
        assert_eq!(env.id.as_deref(), Some("req_1"));
        assert_eq!(env.session.as_deref(), Some("s_1"));
        assert_eq!(env.ts, Some(12.5));
        let text = serde_json::to_string(&env).unwrap();
        assert_eq!(
            serde_json::from_str::<Envelope<ClientEvent>>(&text).unwrap(),
            env
        );
    }

    #[test]
    fn confirmations_rejects_non_bool_string() {
        let json = r#"{"type":"session.create","data":{"capture":"screen","confirmations":"yes"}}"#;
        assert!(serde_json::from_str::<ClientEvent>(json).is_err());
    }

    #[test]
    fn unknown_field_is_rejected() {
        let create_json = r#"{"type":"session.create","data":{"capture":"screen","bogus":123}}"#;
        assert!(serde_json::from_str::<ClientEvent>(create_json).is_err());

        let created_json = r#"{"type":"session.created","data":{"session":"s_1","brain":"helldive/0.1.0","bogus":true}}"#;
        assert!(serde_json::from_str::<BrainEvent>(created_json).is_err());
    }
}
