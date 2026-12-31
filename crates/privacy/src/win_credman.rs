//! Isolated Win32 Credential Manager implementation (`advapi32.dll`).
//!
//! Together with `win_process`, this is the **only** place in
//! `helldive-privacy` allowed to contain `unsafe` code. Every `unsafe` block
//! carries a `// SAFETY:` justification.
//!
//! Security limit: any process running as the same Windows user can read
//! generic credentials stored in Windows Credential Manager.

use std::ptr::{self, NonNull};
use std::sync::atomic::{Ordering, compiler_fence};

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};

use crate::credman::{
    ApiKey, CRED_MAX_KEY_BYTES, CRED_USERNAME, CredError, CredentialStore, finalize_read_key,
    format_target_name, register_key, validate_key,
};
use crate::redact::SharedRedactor;

const _: () = assert!(CRED_MAX_KEY_BYTES == CRED_MAX_CREDENTIAL_BLOB_SIZE as usize);

/// Live Win32 implementation of [`CredentialStore`] backed by generic
/// credentials persisted locally (`CRED_PERSIST_LOCAL_MACHINE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32CredentialStore;

/// Volatile byte wipe that cannot be elided before a secret buffer is freed.
pub(crate) fn wipe_bytes(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        // SAFETY: `b` is a valid, uniquely borrowed writable byte inside
        // `bytes`.
        unsafe {
            ptr::write_volatile(b, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

struct OwnedCred(NonNull<CREDENTIALW>);

impl Drop for OwnedCred {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a valid non-null pointer allocated by `CredReadW`
        // and has not yet been freed. If `CredentialBlob` is non-null and its
        // reported length is within the Win32 cap, we wipe it in place before
        // releasing the OS buffer exactly once with `CredFree`.
        unsafe {
            let cred = self.0.as_ref();
            if !cred.CredentialBlob.is_null()
                && cred.CredentialBlobSize > 0
                && cred.CredentialBlobSize <= CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                let blob = std::slice::from_raw_parts_mut(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                wipe_bytes(blob);
            }
            CredFree(self.0.as_ptr().cast());
        }
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error_code() -> u32 {
    // SAFETY: `GetLastError` reads the calling thread's Win32 error code and
    // has no preconditions.
    unsafe { GetLastError() }
}

impl CredentialStore for Win32CredentialStore {
    fn save(&self, provider: &str, key: &str, redactor: &SharedRedactor) -> Result<(), CredError> {
        register_key(key, redactor);
        let target = format_target_name(provider)?;
        let validated = validate_key(key)?;
        if validated.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(CredError::KeyTooLong {
                max_bytes: CRED_MAX_KEY_BYTES,
            });
        }

        let mut target_w = to_wide_nul(&target);
        let mut user_w = to_wide_nul(CRED_USERNAME);
        let mut blob = validated.as_bytes().to_vec();
        let blob_size = u32::try_from(blob.len()).map_err(|_| CredError::KeyTooLong {
            max_bytes: CRED_MAX_KEY_BYTES,
        })?;

        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target_w.as_mut_ptr(),
            CredentialBlobSize: blob_size,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user_w.as_mut_ptr(),
            ..Default::default()
        };

        // SAFETY: `target_w`, `user_w`, and `blob` are initialized and remain
        // alive and unmoved for the duration of `CredWriteW`. `TargetName` and
        // `UserName` are NUL-terminated UTF-16 strings, and `CredentialBlob`
        // points to `blob_size` valid bytes.
        let ok = unsafe { CredWriteW(&cred, 0) };
        let err_code = if ok == 0 {
            Some(last_error_code())
        } else {
            None
        };
        wipe_bytes(&mut blob);

        if let Some(code) = err_code {
            return Err(CredError::BackendError {
                code: Some(code),
                context: "CredWriteW failed",
            });
        }
        Ok(())
    }

    fn read(&self, provider: &str, redactor: &SharedRedactor) -> Result<Option<ApiKey>, CredError> {
        let target = format_target_name(provider)?;
        let target_w = to_wide_nul(&target);
        let mut raw_ptr: *mut CREDENTIALW = ptr::null_mut();

        // SAFETY: `target_w` is NUL-terminated UTF-16 and `raw_ptr` is a valid
        // writable out-parameter. On success `raw_ptr` is immediately wrapped
        // in `OwnedCred`, which wipes and frees the buffer on every exit path.
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw_ptr) };
        if ok == 0 {
            let code = last_error_code();
            if code == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(CredError::BackendError {
                code: Some(code),
                context: "CredReadW failed",
            });
        }
        let Some(non_null) = NonNull::new(raw_ptr) else {
            return Err(CredError::BackendError {
                code: None,
                context: "CredReadW returned null pointer on success",
            });
        };

        let owned = OwnedCred(non_null);
        // SAFETY: `owned.0` is guaranteed non-null and initialized by `CredReadW`.
        let cred = unsafe { owned.0.as_ref() };
        let blob_len = cred.CredentialBlobSize as usize;
        if cred.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE {
            return Err(CredError::KeyTooLong {
                max_bytes: CRED_MAX_KEY_BYTES,
            });
        }
        if blob_len == 0 || cred.CredentialBlob.is_null() {
            return Err(CredError::EmptyKey);
        }

        // SAFETY: `CredentialBlob` is non-null and `blob_len` is bounded by
        // `CRED_MAX_CREDENTIAL_BLOB_SIZE`. We copy immediately into an owned
        // buffer while `owned` keeps the OS allocation live.
        let copy = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, blob_len) }.to_vec();
        drop(owned);

        let raw = match String::from_utf8(copy) {
            Ok(s) => s,
            Err(err) => {
                let mut bad_bytes = err.into_bytes();
                wipe_bytes(&mut bad_bytes);
                return Err(CredError::InvalidUtf8);
            }
        };

        Ok(Some(finalize_read_key(raw, redactor)?))
    }

    fn delete(&self, provider: &str) -> Result<bool, CredError> {
        let target = format_target_name(provider)?;
        let target_w = to_wide_nul(&target);

        // SAFETY: `target_w` is a valid NUL-terminated UTF-16 string.
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let code = last_error_code();
            if code == ERROR_NOT_FOUND {
                return Ok(false);
            }
            return Err(CredError::BackendError {
                code: Some(code),
                context: "CredDeleteW failed",
            });
        }
        Ok(true)
    }

    fn has_key(&self, provider: &str) -> Result<bool, CredError> {
        let target = format_target_name(provider)?;
        let target_w = to_wide_nul(&target);
        let mut raw_ptr: *mut CREDENTIALW = ptr::null_mut();

        // SAFETY: `target_w` is NUL-terminated UTF-16 and `raw_ptr` is a valid
        // out-parameter. On success `OwnedCred` immediately wipes and frees the
        // OS buffer without copying or returning any secret bytes.
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw_ptr) };
        if ok == 0 {
            let code = last_error_code();
            if code == ERROR_NOT_FOUND {
                return Ok(false);
            }
            return Err(CredError::BackendError {
                code: Some(code),
                context: "CredReadW failed",
            });
        }
        let Some(non_null) = NonNull::new(raw_ptr) else {
            return Err(CredError::BackendError {
                code: None,
                context: "CredReadW returned null pointer on success",
            });
        };
        let _owned = OwnedCred(non_null);
        Ok(true)
    }
}
