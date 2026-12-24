use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capture {
    Screen,
    App,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCreate {
    pub capture: Capture,
    pub confirmations: Option<String>,
    pub app_notes: Option<bool>,
    pub drive_consent: Option<bool>,
    pub owner_nonce: Option<String>,
    pub owner_proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCreated {
    pub provider: String,
    pub decider: String,
    pub stt: String,
    pub routines: bool,
    pub voice_local: bool,
    pub owner_proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientEvent {
    #[serde(rename = "session.create")]
    SessionCreate(SessionCreate),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum BrainEvent {
    #[serde(rename = "session.created")]
    SessionCreated(SessionCreated),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_create_round_trips() {
        let json = r#"{"type":"session.create","capture":"screen"}"#;
        let event: ClientEvent = serde_json::from_str(json).unwrap();
        let text = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<ClientEvent>(&text).unwrap(), event);
    }
}
