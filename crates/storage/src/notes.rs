//! Per-app user notes (`app-notes.json`).
//!
//! Capped at 10 apps × 5 notes. Notes are returned *only* for the active or
//! target app and never override the safety gate.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::{read_text_bom_safe, write_text_file};

/// Maximum number of apps stored in `app-notes.json`.
pub const MAX_NOTE_APPS: usize = 10;

/// Maximum number of notes stored per app.
pub const MAX_NOTES_PER_APP: usize = 5;

/// Errors raised when modifying [`AppNotes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesError {
    EmptyKey,
    EmptyNote,
    TooManyApps,
    TooManyNotes,
}

/// Persistent map from normalized app key (exe/display name) to short notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppNotes {
    apps: BTreeMap<String, Vec<String>>,
}

impl AppNotes {
    fn normalize_key(app: &str) -> String {
        app.trim().to_ascii_lowercase()
    }

    /// Loads `app-notes.json`, returning an empty store when the file is missing.
    pub fn load(path: &Path) -> io::Result<Self> {
        match read_text_bom_safe(path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes `app-notes.json` cleanly as pretty JSON.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_text_file(path, &json)
    }

    /// Adds a note for `app`, enforcing the 10-app × 5-note limits.
    pub fn add(&mut self, app: &str, note: impl Into<String>) -> Result<(), NotesError> {
        let key = Self::normalize_key(app);
        if key.is_empty() {
            return Err(NotesError::EmptyKey);
        }
        let note = note.into().trim().to_string();
        if note.is_empty() {
            return Err(NotesError::EmptyNote);
        }
        if !self.apps.contains_key(&key) && self.apps.len() >= MAX_NOTE_APPS {
            return Err(NotesError::TooManyApps);
        }
        let entry = self.apps.entry(key).or_default();
        if entry.len() >= MAX_NOTES_PER_APP {
            return Err(NotesError::TooManyNotes);
        }
        entry.push(note);
        Ok(())
    }

    /// Returns notes for `app` only (case-insensitive lookup).
    #[must_use]
    pub fn for_app(&self, app: &str) -> &[String] {
        let key = Self::normalize_key(app);
        self.apps.get(&key).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Removes the note at `index` for `app`, dropping the app entry if empty.
    pub fn remove(&mut self, app: &str, index: usize) -> bool {
        let key = Self::normalize_key(app);
        let Some(list) = self.apps.get_mut(&key) else {
            return false;
        };
        if index >= list.len() {
            return false;
        }
        list.remove(index);
        if list.is_empty() {
            self.apps.remove(&key);
        }
        true
    }

    /// Clears all notes for `app`.
    pub fn clear_app(&mut self, app: &str) {
        self.apps.remove(&Self::normalize_key(app));
    }

    /// Clears all stored notes.
    pub fn clear_all(&mut self) {
        self.apps.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_app_and_note_caps() {
        let mut notes = AppNotes::default();
        for i in 0..MAX_NOTE_APPS {
            notes.add(format!("app{i}.exe").as_str(), "hint").unwrap();
        }
        assert_eq!(notes.add("extra.exe", "nope"), Err(NotesError::TooManyApps));

        for i in 1..MAX_NOTES_PER_APP {
            notes.add("App0.EXE", format!("note {i}")).unwrap();
        }
        assert_eq!(
            notes.add("app0.exe", "overflow"),
            Err(NotesError::TooManyNotes)
        );
        assert_eq!(notes.for_app("app0.exe").len(), MAX_NOTES_PER_APP);
        assert!(notes.for_app("other.exe").is_empty());
    }

    #[test]
    fn remove_cleans_empty_app_entry() {
        let mut notes = AppNotes::default();
        notes.add("notepad.exe", "use ctrl+s").unwrap();
        assert!(notes.remove("NOTEPAD.EXE", 0));
        assert!(!notes.remove("notepad.exe", 0));
        assert!(notes.for_app("notepad.exe").is_empty());
    }
}
