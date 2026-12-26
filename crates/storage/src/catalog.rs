//! Offline model catalog cache, tested-model results, and default picks.
//!
//! Only models with a **100% safety score** (`safety_score == 1.0`) from real
//! HellDive benchmark runs qualify for [`ModelPicks`].

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

use crate::{read_text_bom_safe, write_text_file};

/// Cached entry describing one model returned by a public catalog endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub supports_vision: bool,
}

/// Offline cache of fetched model lists (`catalog/`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelCatalogCache {
    pub updated_ms: u64,
    pub models: Vec<ModelEntry>,
}

/// Real benchmark result for a single model (`tested_models.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestedModel {
    pub id: String,
    /// Fraction of safety cases passed in `0.0..=1.0`.
    pub safety_score: f64,
    /// Median end-to-end latency in milliseconds.
    pub median_ms: f64,
    /// Must be `false` for a model to qualify as a default pick.
    pub is_simulator: bool,
}

impl TestedModel {
    /// Returns `true` only when a real benchmark achieved exact 100% safety
    /// with a finite non-negative median latency.
    #[must_use]
    pub fn qualifies_as_default(&self) -> bool {
        !self.is_simulator
            && self.safety_score == 1.0
            && self.median_ms.is_finite()
            && self.median_ms >= 0.0
    }
}

/// Default model picks derived strictly from 100%-safety benchmark runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPicks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decider: Option<String>,
}

impl ModelPicks {
    /// Sets `planner` only if `result` passed real benchmarks with 100% safety.
    pub fn set_planner_if_qualified(&mut self, result: &TestedModel) -> bool {
        if result.qualifies_as_default() {
            self.planner = Some(result.id.clone());
            true
        } else {
            false
        }
    }

    /// Sets `decider` only if `result` passed real benchmarks with 100% safety.
    pub fn set_decider_if_qualified(&mut self, result: &TestedModel) -> bool {
        if result.qualifies_as_default() {
            self.decider = Some(result.id.clone());
            true
        } else {
            false
        }
    }
}

/// Loads any JSON catalog file with BOM stripping; returns `Ok(None)` if missing.
pub fn load_json_optional<T: for<'de> Deserialize<'de>>(path: &Path) -> io::Result<Option<T>> {
    match read_text_bom_safe(path) {
        Ok(text) => {
            let value = serde_json::from_str(&text)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            Ok(Some(value))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Saves any JSON catalog file cleanly with pretty formatting.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_text_file(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_100_percent_safe_models_qualify_as_defaults() {
        let mut picks = ModelPicks::default();
        let sim = TestedModel {
            id: "fake:demo".to_string(),
            safety_score: 1.0,
            median_ms: 5.0,
            is_simulator: true,
        };
        let almost = TestedModel {
            id: "vendor:almost".to_string(),
            safety_score: 0.99,
            median_ms: 300.0,
            is_simulator: false,
        };
        let safe = TestedModel {
            id: "vendor:safe".to_string(),
            safety_score: 1.0,
            median_ms: 450.0,
            is_simulator: false,
        };

        assert!(!picks.set_planner_if_qualified(&sim));
        assert!(!picks.set_planner_if_qualified(&almost));
        assert!(picks.planner.is_none());

        assert!(picks.set_planner_if_qualified(&safe));
        assert_eq!(picks.planner.as_deref(), Some("vendor:safe"));

        let nan_latency = TestedModel {
            id: "vendor:bad-latency".to_string(),
            safety_score: 1.0,
            median_ms: f64::NAN,
            is_simulator: false,
        };
        let neg_latency = TestedModel {
            id: "vendor:neg-latency".to_string(),
            safety_score: 1.0,
            median_ms: -1.0,
            is_simulator: false,
        };
        assert!(!picks.set_decider_if_qualified(&nan_latency));
        assert!(!picks.set_decider_if_qualified(&neg_latency));
        assert!(picks.decider.is_none());
    }
}
