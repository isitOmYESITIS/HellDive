//! Safe, portable UI Automation routines.
//!
//! Routines never store raw coordinates, raw commands, typed secrets, or
//! password fields. `Type` steps store only a 1-based word index into the
//! user's request. Replaying a routine still runs the full safety gate.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

use crate::{read_text_bom_safe, write_text_file};

/// Maximum number of saved routines.
pub const MAX_ROUTINES: usize = 32;

/// Maximum number of steps per routine.
pub const MAX_ROUTINE_STEPS: usize = 40;

/// Errors raised when validating or saving routines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineError {
    EmptyName,
    EmptyField,
    InvalidWordIndex,
    SensitiveRole,
    TooManyRoutines,
    TooManySteps,
}

/// One portable, coordinate-free routine step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum RoutineStep {
    Press {
        role: String,
        label: String,
    },
    Focus {
        role: String,
        label: String,
    },
    Type {
        role: String,
        label: String,
        /// 1-based word index into the user's request (never raw text).
        word_index: usize,
    },
    Plan {
        description: String,
    },
}

impl RoutineStep {
    /// Rejects empty fields, zero word indexes, and password-like roles.
    pub fn validate(&self) -> Result<(), RoutineError> {
        match self {
            Self::Press { role, label } | Self::Focus { role, label } => {
                validate_target(role, label)
            }
            Self::Type {
                role,
                label,
                word_index,
            } => {
                validate_target(role, label)?;
                if *word_index == 0 {
                    return Err(RoutineError::InvalidWordIndex);
                }
                Ok(())
            }
            Self::Plan { description } => {
                if description.trim().is_empty() {
                    return Err(RoutineError::EmptyField);
                }
                Ok(())
            }
        }
    }
}

fn validate_target(role: &str, label: &str) -> Result<(), RoutineError> {
    let r = role.trim().to_ascii_lowercase();
    let l = label.trim().to_ascii_lowercase();
    if r.is_empty() || l.is_empty() {
        return Err(RoutineError::EmptyField);
    }

    const SENSITIVE_SUBSTRINGS: &[&str] = &[
        "password",
        "passwd",
        "passcode",
        "secret",
        "api key",
        "api_key",
        "apikey",
        "credit card",
        "debit card",
        "card number",
        "verification code",
        "one-time",
        "signature",
    ];
    if SENSITIVE_SUBSTRINGS
        .iter()
        .any(|term| r.contains(term) || l.contains(term))
    {
        return Err(RoutineError::SensitiveRole);
    }

    // Match short sensitive abbreviations strictly as whole words so labels
    // like `"shipping"` or roles like `"spinbox"` remain allowed.
    const SENSITIVE_TOKENS: &[&str] = &[
        "pin", "otp", "cvv", "cvc", "csc", "ssn", "2fa", "mfa", "iban",
    ];
    let has_sensitive_token = |text: &str| {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| SENSITIVE_TOKENS.contains(&tok))
    };
    if has_sensitive_token(&r) || has_sensitive_token(&l) {
        return Err(RoutineError::SensitiveRole);
    }
    Ok(())
}

/// Named sequence of validated [`RoutineStep`] items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routine {
    pub name: String,
    pub steps: Vec<RoutineStep>,
}

/// Bounded collection of saved routines (max 32 × 40 steps).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutineStore {
    routines: Vec<Routine>,
}

impl RoutineStore {
    /// Loads routines from JSON, returning an empty store if missing.
    pub fn load(path: &Path) -> io::Result<Self> {
        match read_text_bom_safe(path) {
            Ok(text) => {
                let store: Self = serde_json::from_str(&text)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                store
                    .validate()
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}")))?;
                Ok(store)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Saves routines cleanly as pretty JSON.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}")))?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_text_file(path, &json)
    }

    /// Validates all routines against caps and sensitivity rules.
    pub fn validate(&self) -> Result<(), RoutineError> {
        if self.routines.len() > MAX_ROUTINES {
            return Err(RoutineError::TooManyRoutines);
        }
        for r in &self.routines {
            if r.name.trim().is_empty() {
                return Err(RoutineError::EmptyName);
            }
            if r.steps.len() > MAX_ROUTINE_STEPS {
                return Err(RoutineError::TooManySteps);
            }
            for step in &r.steps {
                step.validate()?;
            }
        }
        Ok(())
    }

    /// Adds a validated routine (replacing any existing routine with the same trimmed name).
    pub fn upsert(&mut self, mut routine: Routine) -> Result<(), RoutineError> {
        routine.name = routine.name.trim().to_owned();
        if routine.name.is_empty() {
            return Err(RoutineError::EmptyName);
        }
        if routine.steps.len() > MAX_ROUTINE_STEPS {
            return Err(RoutineError::TooManySteps);
        }
        for step in &routine.steps {
            step.validate()?;
        }
        if let Some(pos) = self
            .routines
            .iter()
            .position(|r| r.name.trim().eq_ignore_ascii_case(&routine.name))
        {
            self.routines[pos] = routine;
            return Ok(());
        }
        if self.routines.len() >= MAX_ROUTINES {
            return Err(RoutineError::TooManyRoutines);
        }
        self.routines.push(routine);
        Ok(())
    }

    /// Looks up a routine by name (trimmed, case-insensitive).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Routine> {
        let needle = name.trim();
        self.routines
            .iter()
            .find(|r| r.name.trim().eq_ignore_ascii_case(needle))
    }

    /// Returns all saved routines.
    #[must_use]
    pub fn all(&self) -> &[Routine] {
        &self.routines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_sensitive_fields_and_zero_word_index() {
        let mut store = RoutineStore::default();
        let bad_pw = Routine {
            name: "login".to_string(),
            steps: vec![RoutineStep::Type {
                role: "textbox".to_string(),
                label: "Password".to_string(),
                word_index: 2,
            }],
        };
        assert_eq!(store.upsert(bad_pw), Err(RoutineError::SensitiveRole));

        let bad_idx = Routine {
            name: "search".to_string(),
            steps: vec![RoutineStep::Type {
                role: "searchbox".to_string(),
                label: "Search".to_string(),
                word_index: 0,
            }],
        };
        assert_eq!(store.upsert(bad_idx), Err(RoutineError::InvalidWordIndex));

        for label in ["OTP", "Card Number", "PIN", "CVC", "API Key"] {
            let r = Routine {
                name: "bad".to_string(),
                steps: vec![RoutineStep::Type {
                    role: "textbox".to_string(),
                    label: label.to_string(),
                    word_index: 1,
                }],
            };
            assert_eq!(
                store.upsert(r),
                Err(RoutineError::SensitiveRole),
                "should reject sensitive label `{label}`"
            );
        }

        // Harmless words containing short abbreviations as substrings stay allowed.
        let harmless = Routine {
            name: " Shipping ".to_string(),
            steps: vec![RoutineStep::Focus {
                role: "spinbox".to_string(),
                label: "Shipping count".to_string(),
            }],
        };
        assert!(store.upsert(harmless).is_ok());
        assert!(store.get("shipping").is_some());
        assert_eq!(store.all().len(), 1);

        // Unknown fields (e.g., smuggled raw text/coords) are rejected on deserialize.
        let bad_json = r#"{"routines":[{"name":"x","steps":[{"op":"press","role":"button","label":"OK","text":"secret"}]}]}"#;
        assert!(serde_json::from_str::<RoutineStore>(bad_json).is_err());
    }

    #[test]
    fn accepts_valid_routine_and_enforces_limits() {
        let mut store = RoutineStore::default();
        let ok = Routine {
            name: "SearchDocs".to_string(),
            steps: vec![
                RoutineStep::Focus {
                    role: "searchbox".to_string(),
                    label: "Search".to_string(),
                },
                RoutineStep::Type {
                    role: "searchbox".to_string(),
                    label: "Search".to_string(),
                    word_index: 2,
                },
                RoutineStep::Press {
                    role: "button".to_string(),
                    label: "Go".to_string(),
                },
            ],
        };
        store.upsert(ok).unwrap();
        assert!(store.get("searchdocs").is_some());

        let too_many_steps = Routine {
            name: "huge".to_string(),
            steps: vec![
                RoutineStep::Plan {
                    description: "step".to_string(),
                };
                MAX_ROUTINE_STEPS + 1
            ],
        };
        assert_eq!(
            store.upsert(too_many_steps),
            Err(RoutineError::TooManySteps)
        );
    }
}
