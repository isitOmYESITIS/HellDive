use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireCommand {
    pub id: u32,
    pub action: String,
    #[serde(default)]
    pub ax_only: bool,
    #[serde(default)]
    pub confirmed: bool,
    pub image: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComputerCommands {
    pub commands: Vec<WireCommand>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    pub id: u32,
    pub ok: bool,
    pub error: Option<String>,
    pub via: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResults {
    pub results: Vec<CommandResult>,
}
