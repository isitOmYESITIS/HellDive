//! Multi-turn loop safety guards, `ADOPT_NEVER` check, and single-agent lock.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Default turn limit for `dry-run` / `background` / `guide`.
pub const DEFAULT_MAX_TURNS: u32 = 6;

/// Higher turn limit allowed when explicitly running in `drive` mode.
pub const DRIVE_MAX_TURNS: u32 = 10;

/// Stop after this many consecutive turns where zero actions executed.
pub const REFUSED_TURNS_LIMIT: usize = 3;

/// Stop when the exact same command signature repeats this many times in a row.
pub const REPEATED_STEP_LIMIT: usize = 3;

/// Wait interval (ms) after user takeover before considering replanning.
pub const TAKEOVER_IDLE_MS: u64 = 1_500;

/// Cleanup timeout (ms) for releasing held keys/mouse buttons on stop.
pub const LET_GO_TIMEOUT_MS: u64 = 3_000;

/// Windows executables that HellDive must never adopt or drive.
pub const ADOPT_NEVER: &[&str] = &[
    "credentialuibroker.exe",
    "consent.exe",
    "lockapp.exe",
    "windowssecurity.exe",
    "logonui.exe",
];

/// Returns `true` if `exe` matches a protected OS security process.
#[must_use]
pub fn is_adopt_never(exe: &str) -> bool {
    let base = exe
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe)
        .trim()
        .to_ascii_lowercase();
    ADOPT_NEVER.contains(&base.as_str())
}

/// Reason a multi-turn planner run terminated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    Done { summary: String },
    MaxTurns { limit: u32 },
    Timeout { max_seconds: u64 },
    DriveConsentRequired,
    TooManyRefusedTurns { count: usize },
    StuckRepeating { command: String },
    EmptyReply,
    EmergencyStop,
    UserTakeover { reason: String },
    FramesHeld,
    AdoptNeverApp { exe: String },
    StreamAborted { reason: String },
    HookFailed { message: String },
    CaptureFailed { message: String },
    AgentLockBusy,
    ProviderFailed { message: String },
}

/// Tracks stuck/repeat/refusal conditions across consecutive planner turns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoopGuards {
    consecutive_refused_turns: usize,
    last_command_sig: Option<String>,
    repeat_count: usize,
}

impl LoopGuards {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            consecutive_refused_turns: 0,
            last_command_sig: None,
            repeat_count: 0,
        }
    }

    /// Checks a single redacted command signature for stuck repetition.
    pub fn observe_command(&mut self, sig: &str) -> Option<StopReason> {
        if self.last_command_sig.as_deref() == Some(sig) {
            self.repeat_count += 1;
        } else {
            self.last_command_sig = Some(sig.to_owned());
            self.repeat_count = 1;
        }
        if self.repeat_count >= REPEATED_STEP_LIMIT {
            Some(StopReason::StuckRepeating {
                command: sig.to_owned(),
            })
        } else {
            None
        }
    }

    /// Updates consecutive all-refused-turn counter at the end of a turn.
    pub fn record_turn_outcome(
        &mut self,
        executed_count: usize,
        refused_count: usize,
    ) -> Option<StopReason> {
        if executed_count == 0 && refused_count > 0 {
            self.consecutive_refused_turns += 1;
            if self.consecutive_refused_turns >= REFUSED_TURNS_LIMIT {
                return Some(StopReason::TooManyRefusedTurns {
                    count: self.consecutive_refused_turns,
                });
            }
        } else if executed_count > 0 {
            self.consecutive_refused_turns = 0;
        }
        None
    }
}

/// Safe cross-platform single-agent file lock (`create_new`) preventing two
/// HellDive agents from acting concurrently or nesting.
///
/// The launcher/service layer pairs this with the `Local\HellDiveActingLock`
/// Windows named mutex.
#[derive(Debug)]
pub struct ActingLock {
    path: PathBuf,
}

impl ActingLock {
    /// Atomically acquires the lock file at `path`, failing if already held.
    pub fn acquire(path: impl AsRef<Path>) -> Result<Self, StopReason> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = fs::create_dir_all(parent);
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                Ok(Self { path })
            }
            Err(_) => Err(StopReason::AgentLockBusy),
        }
    }

    /// Returns the lockfile path currently owned by this guard.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ActingLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn adopt_never_matches_windows_security_processes() {
        assert!(is_adopt_never("CredentialUIBroker.exe"));
        assert!(is_adopt_never("C:\\Windows\\System32\\consent.exe"));
        assert!(is_adopt_never("LockApp.exe"));
        assert!(!is_adopt_never("notepad.exe"));
    }

    #[test]
    fn guards_stop_on_repeated_commands_and_three_refused_turns() {
        let mut g = LoopGuards::new();
        assert!(g.observe_command("scroll 10 10 0 -100").is_none());
        assert!(g.observe_command("scroll 10 10 0 -100").is_none());
        assert_eq!(
            g.observe_command("scroll 10 10 0 -100"),
            Some(StopReason::StuckRepeating {
                command: "scroll 10 10 0 -100".to_owned()
            })
        );

        let mut g2 = LoopGuards::new();
        assert!(g2.record_turn_outcome(0, 1).is_none());
        assert!(g2.record_turn_outcome(0, 2).is_none());
        assert_eq!(
            g2.record_turn_outcome(0, 1),
            Some(StopReason::TooManyRefusedTurns { count: 3 })
        );

        let mut g3 = LoopGuards::new();
        assert!(g3.record_turn_outcome(0, 1).is_none());
        assert!(g3.record_turn_outcome(1, 0).is_none());
        assert!(g3.record_turn_outcome(0, 1).is_none());
        assert!(g3.record_turn_outcome(0, 1).is_none());
    }

    #[test]
    fn acting_lock_prevents_nesting_and_cleans_up_on_drop() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("helldive-lock-{nanos}.lock"));

        {
            let _lock = ActingLock::acquire(&path).expect("first lock succeeds");
            assert_eq!(
                ActingLock::acquire(&path).unwrap_err(),
                StopReason::AgentLockBusy
            );
        }
        // Released cleanly on Drop.
        assert!(!path.exists());
        let _lock2 = ActingLock::acquire(&path).expect("re-acquire after drop succeeds");
    }
}
