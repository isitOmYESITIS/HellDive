//! Local storage, notes, memory, safe routines, clocks, telemetry, and model
//! catalog caching for HellDive.
//!
//! All data lives locally under `%LOCALAPPDATA%\HellDive\` — zero remote
//! telemetry, zero stored API keys, and UTF-8 BOM-safe file reads (for files
//! written by Windows PowerShell 5.1).
//!
//! The `rusqlite`-backed SQLite `TaskStore` implementation will be added in a
//! follow-up PR so this initial crate stays free of new native dependencies.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::Path;

pub mod catalog;
pub mod clock;
pub mod memory;
pub mod notes;
pub mod routines;
pub mod task;
pub mod telemetry;

/// Strips a single leading UTF-8 BOM (`\u{feff}`), if present.
#[must_use]
pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Reads a UTF-8 text file and strips any leading BOM.
pub fn read_text_bom_safe(path: &Path) -> io::Result<String> {
    let raw = fs::read_to_string(path)?;
    if let Some(stripped) = raw.strip_prefix('\u{feff}') {
        Ok(stripped.to_string())
    } else {
        Ok(raw)
    }
}

/// Writes `contents` to `path`, creating parent directories when missing.
pub fn write_text_file(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use super::strip_bom;

    #[test]
    fn strip_bom_removes_single_leading_bom_only() {
        assert_eq!(strip_bom("\u{feff}{\"ok\":true}"), "{\"ok\":true}");
        assert_eq!(strip_bom("\u{feff}\u{feff}hi"), "\u{feff}hi");
        assert_eq!(strip_bom("plain"), "plain");
    }
}
