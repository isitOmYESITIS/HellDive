//! Isolated Win32 process-inspection implementation for Private mode.
//!
//! This is the **only** module in `helldive-privacy` allowed to contain
//! `unsafe` code. Every `unsafe` block carries a `// SAFETY:` justification.

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, STILL_ACTIVE};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};

use crate::private_mode::{PrivateBindError, ProcessIdentity, ProcessInspector};

/// Live Win32 implementation of [`ProcessInspector`].
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32ProcessInspector;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is a valid non-null process handle returned by
            // `OpenProcess` and is closed exactly once on drop.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

impl ProcessInspector for Win32ProcessInspector {
    fn inspect_process(&self, pid: u32) -> Result<ProcessIdentity, PrivateBindError> {
        if pid == 0 {
            return Err(PrivateBindError::InvalidPid);
        }

        // SAFETY: `OpenProcess` takes plain integer arguments and returns null
        // on failure. Any non-null handle is immediately wrapped in
        // `OwnedHandle` so `CloseHandle` runs on every exit path.
        let raw_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw_handle.is_null() {
            return Err(PrivateBindError::ProcessQueryFailed);
        }
        let handle = OwnedHandle(raw_handle);

        let mut exit_code: u32 = 0;
        // SAFETY: `handle.0` is a live handle with
        // `PROCESS_QUERY_LIMITED_INFORMATION`, and `exit_code` is a valid
        // writable `u32` out-parameter.
        let exit_ok = unsafe { GetExitCodeProcess(handle.0, &mut exit_code) };
        if exit_ok == 0 {
            return Err(PrivateBindError::ProcessQueryFailed);
        }
        if exit_code as i32 != STILL_ACTIVE {
            return Err(PrivateBindError::ProcessExited);
        }

        let mut creation = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit_time = creation;
        let mut kernel_time = creation;
        let mut user_time = creation;
        // SAFETY: `handle.0` is valid and all four `FILETIME` out-pointers
        // reference initialized stack locals for the duration of the call.
        let times_ok = unsafe {
            GetProcessTimes(
                handle.0,
                &mut creation,
                &mut exit_time,
                &mut kernel_time,
                &mut user_time,
            )
        };
        if times_ok == 0 {
            return Err(PrivateBindError::ProcessQueryFailed);
        }

        let creation_time_100ns =
            (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);

        let mut buf = vec![0u16; 1024];
        let mut size = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `handle.0` is valid, `buf` is writable for `size` UTF-16 code
        // units, and `size` is initialized to the buffer length.
        let name_ok =
            unsafe { QueryFullProcessImageNameW(handle.0, 0, buf.as_mut_ptr(), &mut size) };
        if name_ok == 0 || size == 0 {
            return Err(PrivateBindError::MissingExeName);
        }
        let len = (size as usize).min(buf.len());
        let exe_name = String::from_utf16_lossy(&buf[..len]);

        Ok(ProcessIdentity {
            pid,
            creation_time_100ns,
            exe_name,
        })
    }
}
