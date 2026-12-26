//! Atomic writer for `%LOCALAPPDATA%\HellDive\readiness.json`.
//!
//! Contains strictly non-secret installation/runtime metadata (boolean key
//! presence only, never API keys, task prompts, or user screen data).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Non-secret readiness snapshot persisted for diagnostics and install checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessReport {
    pub app: String,
    pub platform: &'static str,
    pub mode: String,
    pub provider: String,
    pub ptt_shortcut: String,
    pub consent_accepted: bool,
    pub onboarding_complete: bool,
    pub key_present: BTreeMap<String, bool>,
    pub updated_at_ms: u64,
}

impl ReadinessReport {
    /// Returns the current UNIX timestamp in milliseconds.
    #[must_use]
    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }
}

/// Resolves `%LOCALAPPDATA%\HellDive\readiness.json` on Windows.
#[must_use]
pub fn default_readiness_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    if base.is_empty() {
        return None;
    }
    Some(PathBuf::from(base).join("HellDive").join("readiness.json"))
}

/// Writes `report` atomically via a sibling temp file, `sync_all`, and rename.
pub fn write_readiness_atomic(path: &Path, report: &ReadinessReport) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(report)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "readiness.json".to_owned());
    let temp_path = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut file = fs::File::create(&temp_path)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ReadinessReport, write_readiness_atomic};
    use std::collections::BTreeMap;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn writes_non_secret_readiness_json_atomically_and_replaces() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("helldive-readiness-{nanos}"));
        let path = dir.join("readiness.json");

        let mut keys = BTreeMap::new();
        keys.insert("openai".to_owned(), true);
        keys.insert("anthropic".to_owned(), false);

        let r1 = ReadinessReport {
            app: "HellDive/0.1.0".to_owned(),
            platform: "windows-x86_64",
            mode: "background".to_owned(),
            provider: "demo".to_owned(),
            ptt_shortcut: "Ctrl+Space".to_owned(),
            consent_accepted: false,
            onboarding_complete: false,
            key_present: keys.clone(),
            updated_at_ms: 100,
        };
        write_readiness_atomic(&path, &r1).expect("first write");

        let r2 = ReadinessReport {
            consent_accepted: true,
            updated_at_ms: 200,
            ..r1
        };
        write_readiness_atomic(&path, &r2).expect("replace write");

        let body = fs::read_to_string(&path).expect("read");
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["consentAccepted"], true);
        assert_eq!(parsed["keyPresent"]["openai"], true);
        assert_eq!(parsed["keyPresent"]["anthropic"], false);
        assert_eq!(parsed["updatedAtMs"], 200);

        let _ = fs::remove_dir_all(&dir);
    }
}
