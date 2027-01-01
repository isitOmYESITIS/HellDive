//! Additional v1 client and brain event payloads matching `helldive-protocol.v1.json`.

use serde::{Deserialize, Serialize};

/// Canonical capability identifiers advertised in `session.create`.
pub const CAPABILITIES: &[&str] = &[
    "ax.query",
    "ax.elements",
    "live",
    "voice.out",
    "draw",
    "draw.visible",
    "routines",
];

/// Canonical client error codes returned in `computer.command.results`.
pub const CLIENT_ERRORS: &[&str] = &[
    "stale_target",
    "no_frame_mapping",
    "no_target_app",
    "off_target_window",
    "off_target_element",
    "element_disabled",
    "background_focus",
    "bad_command",
    "draw_limit",
    "draw_secure_field",
    "draw_paused",
    "secure_field",
    "ax_focus_failed",
];

/// Canonical execution mechanism tags (`observed.via`).
pub const OBSERVED_VIA: &[&str] = &[
    "uia-invoke",
    "uia-focus",
    "uia-value",
    "uia-toggle",
    "uia-select",
    "uia-expand",
    "win-msg",
    "sendinput",
    "dry-run",
    "noop",
    "overlay",
];

/// Client finished sending an audio utterance (`input.audio.end`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputAudioEnd {
    #[serde(default)]
    pub cancelled: bool,
}

/// Client aborted/nacked input and reports released keys/buttons (`computer.input.nack`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputNack {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub released: Vec<String>,
}

/// Task lifecycle command sent by the client (`task.activate|dismiss|finish`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskControl {
    pub id: u64,
}

/// User reply to a confirmation pill (`confirm.reply`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmReply {
    pub id: u32,
    pub approved: bool,
}

/// Focused accessibility metadata without reading values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientAxFocus {
    pub role: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_cmd: Option<u32>,
}

/// Periodic client state snapshot (`client.state`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientState {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frontmost_app: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frontmost_exe: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<[f64; 2]>,
    #[serde(default)]
    pub drive_consent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ax_focus: Option<ClientAxFocus>,
    #[serde(default)]
    pub frames_held: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames_held_since: Option<f64>,
}

/// Metadata accompanying a binary `screen_frame` (`media.frame.meta`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaFrameMeta {
    pub seq: u32,
    pub captured: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_rect: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<String>,
}

/// Live mode start/stop control (`live.start|stop`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveControl {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default)]
    pub speak: bool,
}

/// One UIA element entry (`ax.elements`, max 150 elements per table).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireAxElement {
    pub id: u32,
    pub role: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ancestor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// Accessibility element table or query response (`ax.result|elements`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxElementsPayload {
    pub table: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<WireAxElement>,
    #[serde(default)]
    pub unchanged: bool,
    #[serde(default)]
    pub truncated: bool,
}

/// In-session user memory payload (`memory.set`, max 2000 chars).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemorySet {
    pub text: String,
}

/// Request to insert answer card text into the focused field (`answer.insert`, max 2000 chars).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerInsert {
    pub text: String,
}

/// Overlay drawing lifecycle notification (`draw.event`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawEvent {
    /// `cleared` | `dismissed` | `moved` | `paused` | `resumed`.
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// One portable UIA routine step inside `routines.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRoutineStep {
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// One saved routine inside `routines.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRoutine {
    pub name: String,
    pub steps: Vec<WireRoutineStep>,
}

/// Routine collection pushed from client to brain (`routines.set`, max 32 × 40 steps).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutinesSet {
    pub routines: Vec<WireRoutine>,
}

/// Companion resting/active label update (`computer.label.updated`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelUpdated {
    pub label: String,
}

/// Speculative safety check started (`computer.safety.started`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyStarted {
    pub id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_seq: Option<u32>,
}

/// Speculative safety check completed or withdrawn (`computer.safety.finished`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyFinished {
    pub id: u32,
    #[serde(default)]
    pub withdrawn: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Confirmation pill prompt sent by brain (`confirm.request`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmRequestEvent {
    pub id: u32,
    pub summary: String,
    pub rule_id: String,
    pub countdown_s: u32,
}

/// Assistant spoken/displayed message (`say`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SayEvent {
    pub text: String,
}

/// Task state notification (`task.updated`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskUpdated {
    pub id: u64,
    pub status: String,
    pub origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routine: Option<String>,
}

/// Six+one latency clocks emitted per command (`clock.report`, milliseconds).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockReportEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inf: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fb: Option<f64>,
}

/// Structured error event (`error`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolErrorEvent {
    pub code: String,
    pub message: String,
}

/// Live mode status/transcript/activity update (`live.state|transcript|activity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveStateEvent {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Brain request for fresh UIA elements (`ax.query`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxQueryEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_app: Option<String>,
}
