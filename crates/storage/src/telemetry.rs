//! Opt-in local JSONL telemetry (`%LOCALAPPDATA%\HellDive\runs\*.jsonl`).
//!
//! Zero remote telemetry. Frames and API keys are never written here, and any
//! `message` should already have typed text scrubbed before logging.

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::clock::ClockReport;

/// One line appended to a local run JSONL file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunEvent {
    pub ts_ms: u64,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clocks: Option<ClockReport>,
}

/// Opt-in append-only JSONL writer for a single session run.
#[derive(Debug, Clone)]
pub struct RunLogger {
    enabled: bool,
    path: PathBuf,
}

impl RunLogger {
    /// Creates a logger writing to `path` when `enabled` is `true`.
    #[must_use]
    pub fn new(path: PathBuf, enabled: bool) -> Self {
        Self { enabled, path }
    }

    /// Returns whether local JSONL logging is active.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Returns the target JSONL file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends `event` as one JSON line. No-ops cleanly when disabled.
    pub fn append(&self, event: &RunEvent) -> io::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let mut line = serde_json::to_string(event)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("helldive-storage-{name}-{nanos}.jsonl"))
    }

    #[test]
    fn disabled_logger_does_not_create_file() {
        let path = temp_path("disabled");
        let logger = RunLogger::new(path.clone(), false);
        logger
            .append(&RunEvent {
                ts_ms: 1,
                kind: "step".to_string(),
                message: Some("hi".to_string()),
                clocks: None,
            })
            .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn enabled_logger_appends_jsonl_lines() {
        let path = temp_path("enabled");
        let logger = RunLogger::new(path.clone(), true);
        logger
            .append(&RunEvent {
                ts_ms: 10,
                kind: "start".to_string(),
                message: None,
                clocks: None,
            })
            .unwrap();
        logger
            .append(&RunEvent {
                ts_ms: 25,
                kind: "done".to_string(),
                message: Some("[typed 8 chars: text]".to_string()),
                clocks: Some(ClockReport::default()),
            })
            .unwrap();

        let content = fs::read_to_string(&path).unwrap();
        let _ = fs::remove_file(&path);
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: RunEvent = serde_json::from_str(lines[0]).unwrap();
        let second: RunEvent = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(first.kind, "start");
        assert_eq!(second.message.as_deref(), Some("[typed 8 chars: text]"));
    }
}
