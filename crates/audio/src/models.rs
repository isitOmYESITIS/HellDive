//! Local speech model catalog, safe allowlisted filesystem management, and
//! pure-Rust SHA-256 verification (FIPS 180-4) for `%LOCALAPPDATA%\HellDive\models\`.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Metadata for a supported local speech-to-text model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub size_label: &'static str,
    pub languages: &'static str,
    pub filename: &'static str,
    pub recommended: bool,
    /// Verified release SHA-256 (lowercase hex) once pinned for auto-download.
    pub expected_sha256: Option<&'static str>,
}

/// Canonical catalog matching the desktop Settings UI.
pub const SPEECH_MODEL_CATALOG: &[SpeechModelSpec] = &[
    SpeechModelSpec {
        id: "parakeet:v3",
        name: "Parakeet v3",
        size_label: "670 MB",
        languages: "25 European languages",
        filename: "parakeet-tdt-0.6b-v3.onnx",
        recommended: true,
        expected_sha256: None,
    },
    SpeechModelSpec {
        id: "canary:180m-flash",
        name: "Canary 180M Flash",
        size_label: "580 MB",
        languages: "English, French, German, Spanish",
        filename: "canary-180m-flash.onnx",
        recommended: false,
        expected_sha256: None,
    },
    SpeechModelSpec {
        id: "whisper:small",
        name: "Whisper Small",
        size_label: "250 MB",
        languages: "99 languages",
        filename: "ggml-small.bin",
        recommended: false,
        expected_sha256: None,
    },
    SpeechModelSpec {
        id: "whisper:turbo",
        name: "Whisper Turbo",
        size_label: "1.1 GB",
        languages: "99 languages",
        filename: "ggml-large-v3-turbo.bin",
        recommended: false,
        expected_sha256: None,
    },
];

/// Current on-disk status for one catalog entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechModelEntry {
    pub spec: SpeechModelSpec,
    pub installed: bool,
    pub path: PathBuf,
}

/// Resolves `%LOCALAPPDATA%\HellDive\models` on Windows.
#[must_use]
pub fn default_models_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    if base.is_empty() {
        return None;
    }
    Some(PathBuf::from(base).join("HellDive").join("models"))
}

/// Finds a catalog spec strictly by exact allowlisted ID (prevents path traversal).
#[must_use]
pub fn find_speech_model(id: &str) -> Option<&'static SpeechModelSpec> {
    let norm = id.trim();
    SPEECH_MODEL_CATALOG.iter().find(|s| s.id == norm)
}

/// Scans `models_dir` and returns real on-disk installation status for every model.
#[must_use]
pub fn list_local_speech_models(models_dir: &Path) -> Vec<SpeechModelEntry> {
    SPEECH_MODEL_CATALOG
        .iter()
        .copied()
        .map(|spec| {
            let path = models_dir.join(spec.filename);
            let installed = fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_file() && m.len() > 0)
                .unwrap_or(false);
            SpeechModelEntry {
                spec,
                installed,
                path,
            }
        })
        .collect()
}

/// Deletes an allowlisted local model file if present inside `models_dir`.
/// Returns `Ok(true)` if removed, `Ok(false)` if it was already absent.
pub fn remove_local_speech_model(models_dir: &Path, id: &str) -> Result<bool, String> {
    let spec = find_speech_model(id).ok_or_else(|| format!("unknown speech model `{id}`"))?;
    let path = models_dir.join(spec.filename);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("failed to inspect model file: {e}")),
    };
    if !meta.file_type().is_file() {
        return Err("refusing to remove non-regular model path".to_owned());
    }
    fs::remove_file(&path).map_err(|e| format!("failed to remove model file: {e}"))?;
    Ok(true)
}

/// Pure-Rust SHA-256 digest (FIPS 180-4) returning lowercase hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize_hex()
}

/// Streams a regular file through SHA-256 and compares against `expected_hex`.
pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("model path is not a regular file".to_owned());
    }
    let mut file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize_hex().eq_ignore_ascii_case(expected_hex.trim()))
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        let mut i = 0usize;
        while i < data.len() {
            let take = (64 - self.buf_len).min(data.len() - i);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[i..i + take]);
            self.buf_len += take;
            i += take;
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.state {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn sha256_matches_nist_vectors_and_manages_allowlisted_models() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("helldive-models-{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir");
        let p = dir.join("ggml-small.bin");
        fs::write(&p, b"abc").expect("write");

        assert!(
            verify_file_sha256(
                &p,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            )
            .unwrap()
        );
        assert!(!verify_file_sha256(&p, "deadbeef").unwrap());

        let entries = list_local_speech_models(&dir);
        assert!(
            entries
                .iter()
                .any(|e| e.spec.id == "whisper:small" && e.installed)
        );
        assert!(
            entries
                .iter()
                .any(|e| e.spec.id == "parakeet:v3" && !e.installed)
        );

        assert!(remove_local_speech_model(&dir, "../etc/passwd").is_err());
        assert!(remove_local_speech_model(&dir, "whisper:small").unwrap());
        assert!(!remove_local_speech_model(&dir, "whisper:small").unwrap());
        let _ = fs::remove_dir_all(&dir);
    }
}
