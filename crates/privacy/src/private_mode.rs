//! Pure Private mode process-identity and PID-reuse checks.
//!
//! Uses [`ProcessInspector`] as a trait seam so all checks remain 100%
//! offline-testable; real Win32 calls live strictly in `win_process`.

use std::fmt;

/// Verified identity snapshot of a bound Private-mode process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    /// Windows `FILETIME` process creation time packed as 100 ns ticks.
    pub creation_time_100ns: u64,
    /// Executable basename or full path (compared by lowercase basename).
    pub exe_name: String,
}

/// Reason a Private-mode process check refused to bind or continue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateBindError {
    /// `WindowsTerminal.exe` hosts tabs from multiple programs and can leak
    /// unrelated apps. Advise `conhost.exe powershell` instead.
    RefusedWindowsTerminal,
    /// `ApplicationFrameHost.exe` is a shared Store-app host frame; resolve
    /// the real Store app executable first.
    RefusedApplicationFrameHost,
    InvalidPid,
    ProcessExited,
    PidReused,
    ProcessQueryFailed,
    MissingExeName,
}

impl fmt::Display for PrivateBindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RefusedWindowsTerminal => write!(
                f,
                "cannot bind WindowsTerminal in Private mode; use `conhost.exe powershell` instead"
            ),
            Self::RefusedApplicationFrameHost => write!(
                f,
                "cannot bind ApplicationFrameHost in Private mode; resolve the actual Store app exe"
            ),
            Self::InvalidPid => write!(f, "invalid process ID (0)"),
            Self::ProcessExited => write!(f, "bound process has exited"),
            Self::PidReused => write!(f, "bound PID no longer matches original process identity"),
            Self::ProcessQueryFailed => write!(f, "failed to query process identity"),
            Self::MissingExeName => write!(f, "process executable name is empty or unavailable"),
        }
    }
}

impl std::error::Error for PrivateBindError {}

/// Trait seam for querying a live process by PID (offline fakes in tests,
/// `win_process::Win32ProcessInspector` on Windows).
pub trait ProcessInspector {
    fn inspect_process(&self, pid: u32) -> Result<ProcessIdentity, PrivateBindError>;
}

/// Rejects multi-program / shared-host executables that cannot safely bound
/// Private mode.
pub fn check_private_target_exe(exe_name: &str) -> Result<(), PrivateBindError> {
    let base = exe_basename_lower(exe_name);
    if base.is_empty() {
        return Err(PrivateBindError::MissingExeName);
    }
    if base == "windowsterminal.exe" || base == "windowsterminal" {
        return Err(PrivateBindError::RefusedWindowsTerminal);
    }
    if base == "applicationframehost.exe" || base == "applicationframehost" {
        return Err(PrivateBindError::RefusedApplicationFrameHost);
    }
    Ok(())
}

/// Verifies an observed process snapshot matches the bound Private-mode
/// process identity (rejecting PID reuse, exe mismatch, or missing data).
pub fn verify_bound_process(
    expected: &ProcessIdentity,
    observed: Option<&ProcessIdentity>,
) -> Result<(), PrivateBindError> {
    if expected.pid == 0 {
        return Err(PrivateBindError::InvalidPid);
    }
    check_private_target_exe(&expected.exe_name)?;

    let Some(obs) = observed else {
        return Err(PrivateBindError::ProcessQueryFailed);
    };
    if obs.pid == 0 {
        return Err(PrivateBindError::InvalidPid);
    }
    check_private_target_exe(&obs.exe_name)?;

    if obs.pid != expected.pid || obs.creation_time_100ns != expected.creation_time_100ns {
        return Err(PrivateBindError::PidReused);
    }
    if exe_basename_lower(&obs.exe_name) != exe_basename_lower(&expected.exe_name) {
        return Err(PrivateBindError::PidReused);
    }
    Ok(())
}

/// Queries `expected.pid` through `inspector` and verifies identity match.
pub fn verify_live_process(
    expected: &ProcessIdentity,
    inspector: &impl ProcessInspector,
) -> Result<(), PrivateBindError> {
    if expected.pid == 0 {
        return Err(PrivateBindError::InvalidPid);
    }
    let observed = inspector.inspect_process(expected.pid)?;
    verify_bound_process(expected, Some(&observed))
}

fn exe_basename_lower(exe: &str) -> String {
    exe.trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe.trim())
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{
        PrivateBindError, ProcessIdentity, ProcessInspector, check_private_target_exe,
        verify_bound_process, verify_live_process,
    };

    struct FakeInspector {
        result: Result<ProcessIdentity, PrivateBindError>,
    }

    impl ProcessInspector for FakeInspector {
        fn inspect_process(&self, _pid: u32) -> Result<ProcessIdentity, PrivateBindError> {
            self.result.clone()
        }
    }

    #[test]
    fn refuses_windows_terminal_and_application_frame_host() {
        assert_eq!(
            check_private_target_exe("C:\\Program Files\\WindowsApps\\WindowsTerminal.exe"),
            Err(PrivateBindError::RefusedWindowsTerminal)
        );
        assert_eq!(
            check_private_target_exe("windowsterminal"),
            Err(PrivateBindError::RefusedWindowsTerminal)
        );
        assert_eq!(
            check_private_target_exe("C:\\Windows\\System32\\ApplicationFrameHost.exe"),
            Err(PrivateBindError::RefusedApplicationFrameHost)
        );
        assert_eq!(
            check_private_target_exe("   "),
            Err(PrivateBindError::MissingExeName)
        );
        assert!(check_private_target_exe("notepad.exe").is_ok());
    }

    #[test]
    fn detects_pid_reuse_exe_mismatch_and_exited_process() {
        let bound = ProcessIdentity {
            pid: 4242,
            creation_time_100ns: 133_000_000_000_000_000,
            exe_name: "C:\\Windows\\System32\\notepad.exe".to_owned(),
        };

        let same = ProcessIdentity {
            exe_name: "Notepad.exe".to_owned(),
            ..bound.clone()
        };
        assert!(verify_bound_process(&bound, Some(&same)).is_ok());

        // Different creation time => PID reuse!
        let reused_time = ProcessIdentity {
            creation_time_100ns: bound.creation_time_100ns + 1,
            ..bound.clone()
        };
        assert_eq!(
            verify_bound_process(&bound, Some(&reused_time)),
            Err(PrivateBindError::PidReused)
        );

        // Different exe name => PID reuse!
        let reused_exe = ProcessIdentity {
            exe_name: "calc.exe".to_owned(),
            ..bound.clone()
        };
        assert_eq!(
            verify_bound_process(&bound, Some(&reused_exe)),
            Err(PrivateBindError::PidReused)
        );

        // Missing observation fails closed.
        assert_eq!(
            verify_bound_process(&bound, None),
            Err(PrivateBindError::ProcessQueryFailed)
        );

        let exited_inspector = FakeInspector {
            result: Err(PrivateBindError::ProcessExited),
        };
        assert_eq!(
            verify_live_process(&bound, &exited_inspector),
            Err(PrivateBindError::ProcessExited)
        );

        let ok_inspector = FakeInspector { result: Ok(same) };
        assert!(verify_live_process(&bound, &ok_inspector).is_ok());
    }
}
