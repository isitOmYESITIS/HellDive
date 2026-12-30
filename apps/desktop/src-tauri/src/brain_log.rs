//! Rotating, redacted diagnostic logger (`%LOCALAPPDATA%\HellDive\logs\brain.log`).
//!
//! Safety guarantees:
//! - Every message is scrubbed through [`SharedRedactor`] before touching disk
//!   and again when tailed into a diagnostic report.
//! - Control characters (`\r`, `\n`, tabs, etc.) are normalized to spaces so
//!   untrusted strings cannot forge additional log records.
//! - Rotation bounds total disk footprint to `(max_backups + 1) * max_file_bytes`
//!   (default: 3 × 1 MiB = 3 MiB max).
//! - Refuses non-regular target files instead of appending to directories or
//!   special paths.

#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use helldive_privacy::{SECRET_PLACEHOLDER, SharedRedactor};

/// Maximum size of a single `brain.log` file before rotation (1 MiB).
pub const MAX_LOG_FILE_BYTES: u64 = 1024 * 1024;

/// Number of rotated backup files retained (`brain.log.1` .. `brain.log.2`).
pub const MAX_LOG_BACKUPS: usize = 2;

/// Maximum UTF-8 bytes kept per log line after redaction.
pub const MAX_LOG_LINE_BYTES: usize = 4 * 1024;

/// Maximum trailing bytes read into `copy_diagnostic_report` (16 KiB).
pub const MAX_DIAGNOSTIC_TAIL_BYTES: usize = 16 * 1024;

/// Resolves `%LOCALAPPDATA%\HellDive\logs\brain.log` on Windows.
#[must_use]
pub fn default_brain_log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    if base.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(base)
            .join("HellDive")
            .join("logs")
            .join("brain.log"),
    )
}

/// Thread-safe, bounded rotating log writer.
pub struct BrainLog {
    path: PathBuf,
    max_file_bytes: u64,
    max_backups: usize,
    lock: Mutex<()>,
}

impl BrainLog {
    /// Creates a logger with production defaults (1 MiB × 3 files max).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self::with_limits(path, MAX_LOG_FILE_BYTES, MAX_LOG_BACKUPS)
    }

    /// Creates a logger with custom rotation limits (used by unit tests).
    #[must_use]
    pub fn with_limits(path: PathBuf, max_file_bytes: u64, max_backups: usize) -> Self {
        Self {
            path,
            max_file_bytes: max_file_bytes.max(128),
            max_backups,
            lock: Mutex::new(()),
        }
    }

    /// Appends a single scrubbed, single-line record, rotating when needed.
    pub fn append_event(
        &self,
        redactor: &SharedRedactor,
        level: &str,
        event: &str,
        detail: &str,
    ) -> io::Result<()> {
        let line = format_log_line(redactor, now_ms(), level, event, detail);
        let line_bytes = line.as_bytes();

        let _guard = self
            .lock
            .lock()
            .map_err(|_| io::Error::other("brain log lock poisoned"))?;

        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let current_len = match fs::metadata(&self.path) {
            Ok(meta) => {
                if !meta.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "brain log path is not a regular file",
                    ));
                }
                meta.len()
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };

        if current_len > 0
            && current_len.saturating_add(line_bytes.len() as u64) > self.max_file_bytes
        {
            self.rotate_locked()?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line_bytes)?;
        file.flush()?;
        Ok(())
    }

    /// Reads up to the last `max_bytes` of `brain.log` and re-scrubs every line
    /// before returning (so newly learned secrets are also masked).
    #[must_use]
    pub fn read_tail_scrubbed(&self, redactor: &SharedRedactor, max_bytes: usize) -> Vec<String> {
        if max_bytes == 0 {
            return Vec::new();
        }
        let Ok(_guard) = self.lock.lock() else {
            return Vec::new();
        };
        let Ok(meta) = fs::metadata(&self.path) else {
            return Vec::new();
        };
        if !meta.is_file() || meta.len() == 0 {
            return Vec::new();
        }
        let Ok(mut file) = File::open(&self.path) else {
            return Vec::new();
        };

        let file_len = meta.len();
        let take = (max_bytes as u64).min(file_len);
        let seeked_mid_file = take < file_len;
        if seeked_mid_file && file.seek(SeekFrom::End(-(take as i64))).is_err() {
            return Vec::new();
        }

        let mut buf = Vec::with_capacity(usize::try_from(take).unwrap_or(0));
        if file.take(take).read_to_end(&mut buf).is_err() {
            return Vec::new();
        }

        let raw = String::from_utf8_lossy(&buf);
        let mut lines = raw.lines();
        if seeked_mid_file {
            // Drop partial leading line when seeking into the middle of the file.
            let _ = lines.next();
        }
        lines
            .map(|l| sanitize_single_line(redactor, l, MAX_LOG_LINE_BYTES))
            .filter(|l| !l.is_empty())
            .collect()
    }

    fn rotate_locked(&self) -> io::Result<()> {
        if self.max_backups == 0 {
            let _ = fs::remove_file(&self.path);
            return Ok(());
        }

        let oldest = backup_path(&self.path, self.max_backups);
        if oldest.exists() {
            let _ = fs::remove_file(&oldest);
        }

        for idx in (1..self.max_backups).rev() {
            let src = backup_path(&self.path, idx);
            let dst = backup_path(&self.path, idx + 1);
            if src.exists() {
                if dst.exists() {
                    let _ = fs::remove_file(&dst);
                }
                fs::rename(&src, &dst)?;
            }
        }

        let first = backup_path(&self.path, 1);
        if first.exists() {
            let _ = fs::remove_file(&first);
        }
        fs::rename(&self.path, &first)?;
        Ok(())
    }
}

fn backup_path(base: &Path, index: usize) -> PathBuf {
    let name = base
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "brain.log".to_owned());
    base.with_file_name(format!("{name}.{index}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn format_log_line(
    redactor: &SharedRedactor,
    ts_ms: u64,
    level: &str,
    event: &str,
    detail: &str,
) -> String {
    let lvl = sanitize_single_line(redactor, level, 16);
    let ev = sanitize_single_line(redactor, event, 64);
    let det = sanitize_single_line(redactor, detail, MAX_LOG_LINE_BYTES);
    if det.is_empty() {
        format!("{ts_ms} [{lvl}] {ev}\n")
    } else {
        format!("{ts_ms} [{lvl}] {ev}: {det}\n")
    }
}

fn sanitize_single_line(redactor: &SharedRedactor, raw: &str, max_bytes: usize) -> String {
    let scrubbed = redactor.scrub_for_storage(raw.trim());
    let flat: String = scrubbed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    truncate_utf8_bytes(&flat, max_bytes)
}

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let reserve = 3usize.min(max_bytes);
    let limit = max_bytes - reserve;
    let mut end = 0usize;
    for (idx, ch) in input.char_indices() {
        let next = idx + ch.len_utf8();
        if next > limit {
            break;
        }
        end = next;
    }
    // Avoid cutting a `[REDACTED_SECRET]` marker in half.
    if let Some(pos) = input[..end].rfind('[')
        && pos + SECRET_PLACEHOLDER.len() > end
        && input[pos..].starts_with(SECRET_PLACEHOLDER)
    {
        end = pos;
    }
    format!("{}...", &input[..end])
}

#[cfg(test)]
mod tests {
    use super::{BrainLog, backup_path};
    use helldive_privacy::{PrivacyRedactor, SharedRedactor};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("helldive-brainlog-{label}-{nanos}"))
    }

    #[test]
    fn rotates_within_backup_cap_and_scrubs_secrets_and_newlines() {
        let dir = temp_dir("rotate");
        let path = dir.join("brain.log");
        let log = BrainLog::with_limits(path.clone(), 160, 2);
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let secret = "sk-brainlog-canary-445566";
        redactor.remember_secret(secret);

        for i in 0..10 {
            let msg = format!("step={i}\nFORGED key={secret} {}", "a".repeat(40));
            log.append_event(&redactor, "INFO", "tick", &msg)
                .expect("append");
        }

        // Only brain.log, .1, .2 exist (.3 must never accumulate).
        assert!(path.exists());
        assert!(backup_path(&path, 1).exists());
        assert!(backup_path(&path, 2).exists());
        assert!(!backup_path(&path, 3).exists());

        for p in [&path, &backup_path(&path, 1), &backup_path(&path, 2)] {
            let body = fs::read_to_string(p).expect("read");
            assert!(!body.contains(secret), "secret leaked into {}", p.display());
            assert!(!body.contains("\nFORGED"), "newline forged log record");
        }

        // Tail respects byte cap and re-scrubs newly remembered secrets.
        let late_secret = "sk-late-learned-778899";
        let raw_redactor = SharedRedactor::new(PrivacyRedactor::new());
        log.append_event(&raw_redactor, "WARN", "late", late_secret)
            .expect("append late");
        raw_redactor.remember_secret(late_secret);
        let tail = log.read_tail_scrubbed(&raw_redactor, 200);
        assert!(!tail.is_empty());
        assert!(tail.iter().all(|l| !l.contains(late_secret)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_directory_target_and_handles_utf8_truncation() {
        let dir = temp_dir("dir");
        fs::create_dir_all(&dir).expect("mkdir");
        let log = BrainLog::new(dir.clone());
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        assert!(log.append_event(&redactor, "INFO", "x", "y").is_err());

        let multi = "é".repeat(100);
        let cut = super::truncate_utf8_bytes(&multi, 15);
        assert!(cut.len() <= 15);
        assert!(cut.ends_with("..."));

        let _ = fs::remove_dir_all(&dir);
    }
}
