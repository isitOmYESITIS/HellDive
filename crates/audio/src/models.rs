//! Local speech model catalog, safe allowlisted filesystem management,
//! pure-Rust SHA-256 verification (FIPS 180-4), and immutable pinned
//! HuggingFace downloads for `%LOCALAPPDATA%\HellDive\models\`.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// One immutable file belonging to a local speech model bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechModelFileSpec {
    /// Relative destination path inside `models_dir` (never traverses `..`).
    pub rel_path: &'static str,
    /// Immutable HTTPS URL pinned to an exact HuggingFace commit SHA.
    pub url: &'static str,
    /// Exact expected byte length.
    pub size_bytes: u64,
    /// Verified lowercase hex SHA-256 digest.
    pub sha256: &'static str,
}

/// Metadata for a supported local speech-to-text model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub size_label: &'static str,
    pub languages: &'static str,
    /// Primary model relative path (kept for display/backward compatibility).
    pub filename: &'static str,
    pub recommended: bool,
    /// Verified release SHA-256 (lowercase hex) for the primary model file.
    pub expected_sha256: Option<&'static str>,
    /// All immutable files required for this model (verified atomically).
    pub files: &'static [SpeechModelFileSpec],
}

const PARAKEET_V3_FILES: &[SpeechModelFileSpec] = &[
    SpeechModelFileSpec {
        rel_path: "parakeet-v3/encoder-model.int8.onnx",
        url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/encoder-model.int8.onnx",
        size_bytes: 636_386_400,
        sha256: "9aae7296cc0207f48dab8f983a8a359ec21cf7bdc224d0e70af1a817681cc441",
    },
    SpeechModelFileSpec {
        rel_path: "parakeet-v3/decoder_joint-model.int8.onnx",
        url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/decoder_joint-model.int8.onnx",
        size_bytes: 23_543_873,
        sha256: "4a4a463225c6fb65618ce2d26b4a38e825a372a170b7dcbc1cd23a3e6d6dc5b0",
    },
    SpeechModelFileSpec {
        rel_path: "parakeet-v3/nemo128.onnx",
        url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/nemo128.onnx",
        size_bytes: 138_778,
        sha256: "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07",
    },
    SpeechModelFileSpec {
        rel_path: "parakeet-v3/vocab.txt",
        url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/vocab.txt",
        size_bytes: 93_939,
        sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
    SpeechModelFileSpec {
        rel_path: "parakeet-v3/config.json",
        url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/config.json",
        size_bytes: 221,
        sha256: "eaab520009b972fb278a2ecdadb80661031aac7d14cda8b23b6a89eefe1ddd1c",
    },
];

const CANARY_180M_FLASH_FILES: &[SpeechModelFileSpec] = &[
    SpeechModelFileSpec {
        rel_path: "canary-180m-flash/encoder-model.int8.onnx",
        url: "https://huggingface.co/istupakov/canary-180m-flash-onnx/resolve/ff367fd5fdee8c217714dbbdae89122874aab97a/encoder-model.int8.onnx",
        size_bytes: 133_449_056,
        sha256: "c2f6bd7b5f1e91438498fc42b05d8037845659dea03f5f45652a9cfefe231148",
    },
    SpeechModelFileSpec {
        rel_path: "canary-180m-flash/decoder-model.int8.onnx",
        url: "https://huggingface.co/istupakov/canary-180m-flash-onnx/resolve/ff367fd5fdee8c217714dbbdae89122874aab97a/decoder-model.int8.onnx",
        size_bytes: 85_230_868,
        sha256: "8016425eca11218194d0a6b0809e36f321f2aec1773004d3c282f10f1abf6842",
    },
    SpeechModelFileSpec {
        rel_path: "canary-180m-flash/vocab.txt",
        url: "https://huggingface.co/istupakov/canary-180m-flash-onnx/resolve/ff367fd5fdee8c217714dbbdae89122874aab97a/vocab.txt",
        size_bytes: 53_555,
        sha256: "2dae6fc7815f9640645e0c765522b278ee0cef49b482d91f6913e334628d3e77",
    },
    SpeechModelFileSpec {
        rel_path: "canary-180m-flash/config.json",
        url: "https://huggingface.co/istupakov/canary-180m-flash-onnx/resolve/ff367fd5fdee8c217714dbbdae89122874aab97a/config.json",
        size_bytes: 193,
        sha256: "9aaa81c1b2c812b338e9ad4fbe008ce5e8f0dea54adcf7730b5409af0e494734",
    },
];

const WHISPER_SMALL_FILES: &[SpeechModelFileSpec] = &[SpeechModelFileSpec {
    rel_path: "ggml-small.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.bin",
    size_bytes: 487_601_967,
    sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
}];

const WHISPER_TURBO_FILES: &[SpeechModelFileSpec] = &[SpeechModelFileSpec {
    rel_path: "ggml-large-v3-turbo.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo.bin",
    size_bytes: 1_624_555_275,
    sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
}];

/// Canonical catalog matching the desktop Settings UI.
/// Every URL is pinned to an immutable HuggingFace commit SHA verified against
/// the HuggingFace Hub API with exact byte sizes and SHA-256 digests.
pub const SPEECH_MODEL_CATALOG: &[SpeechModelSpec] = &[
    SpeechModelSpec {
        id: "parakeet:v3",
        name: "Parakeet v3",
        size_label: "660 MB",
        languages: "25 European languages",
        filename: "parakeet-v3/encoder-model.int8.onnx",
        recommended: true,
        expected_sha256: Some("9aae7296cc0207f48dab8f983a8a359ec21cf7bdc224d0e70af1a817681cc441"),
        files: PARAKEET_V3_FILES,
    },
    SpeechModelSpec {
        id: "canary:180m-flash",
        name: "Canary 180M Flash",
        size_label: "219 MB",
        languages: "English, French, German, Spanish",
        filename: "canary-180m-flash/encoder-model.int8.onnx",
        recommended: false,
        expected_sha256: Some("c2f6bd7b5f1e91438498fc42b05d8037845659dea03f5f45652a9cfefe231148"),
        files: CANARY_180M_FLASH_FILES,
    },
    SpeechModelSpec {
        id: "whisper:small",
        name: "Whisper Small",
        size_label: "488 MB",
        languages: "99 languages",
        filename: "ggml-small.bin",
        recommended: false,
        expected_sha256: Some("1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"),
        files: WHISPER_SMALL_FILES,
    },
    SpeechModelSpec {
        id: "whisper:turbo",
        name: "Whisper Turbo",
        size_label: "1.62 GB",
        languages: "99 languages",
        filename: "ggml-large-v3-turbo.bin",
        recommended: false,
        expected_sha256: Some("1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69"),
        files: WHISPER_TURBO_FILES,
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

fn safe_model_path(models_dir: &Path, rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.contains('\\') || rel.starts_with('/') || rel.contains(':') {
        return Err(format!("invalid model relative path `{rel}`"));
    }
    let mut out = models_dir.to_path_buf();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("disallowed segment in model path `{rel}`"));
        }
        out.push(seg);
    }
    Ok(out)
}

/// Scans `models_dir` and returns real on-disk installation status for every model.
/// A multi-file model is marked installed only when **every** pinned file exists
/// as a non-empty regular file with its exact expected size.
#[must_use]
pub fn list_local_speech_models(models_dir: &Path) -> Vec<SpeechModelEntry> {
    SPEECH_MODEL_CATALOG
        .iter()
        .copied()
        .map(|spec| {
            let path = safe_model_path(models_dir, spec.filename)
                .unwrap_or_else(|_| models_dir.join(spec.filename));
            let installed = !spec.files.is_empty()
                && spec.files.iter().all(|f| {
                    let Ok(fp) = safe_model_path(models_dir, f.rel_path) else {
                        return false;
                    };
                    fs::symlink_metadata(&fp)
                        .map(|m| m.file_type().is_file() && m.len() == f.size_bytes)
                        .unwrap_or(false)
                });
            SpeechModelEntry {
                spec,
                installed,
                path,
            }
        })
        .collect()
}

/// Deletes all allowlisted files belonging to a local model inside `models_dir`.
/// Returns `Ok(true)` if at least one file was removed, `Ok(false)` if absent.
pub fn remove_local_speech_model(models_dir: &Path, id: &str) -> Result<bool, String> {
    let spec = find_speech_model(id).ok_or_else(|| format!("unknown speech model `{id}`"))?;
    let mut removed_any = false;
    for f in spec.files {
        let path = safe_model_path(models_dir, f.rel_path)?;
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("failed to inspect model file: {e}")),
        };
        if !meta.file_type().is_file() {
            return Err("refusing to remove non-regular model path".to_owned());
        }
        fs::remove_file(&path).map_err(|e| format!("failed to remove model file: {e}"))?;
        removed_any = true;
    }
    // Remove empty subdirectory if this was a bundled model.
    if let Some((dir, _)) = spec.filename.split_once('/') {
        let subdir = models_dir.join(dir);
        let _ = fs::remove_dir(subdir);
    }
    Ok(removed_any)
}

/// Streams and SHA-256-verifies every pinned file for `id` into `models_dir`.
/// Downloads to `.part` temporary files, enforces exact byte length and
/// lowercase hex SHA-256, and atomically renames only after verification passes.
#[cfg(feature = "cloud-stt")]
pub async fn download_and_verify_speech_model(
    models_dir: &Path,
    id: &str,
) -> Result<PathBuf, String> {
    use futures_util::StreamExt as _;
    use std::io::Write as _;

    let spec = find_speech_model(id).ok_or_else(|| format!("unknown speech model `{id}`"))?;
    if spec.files.is_empty() {
        return Err(format!("no pinned files configured for `{id}`"));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| format!("http client error: {e}"))?;

    for f in spec.files {
        if !f.url.starts_with("https://huggingface.co/") {
            return Err(format!("refusing non-HuggingFace URL for `{}`", f.rel_path));
        }
        let dest = safe_model_path(models_dir, f.rel_path)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        if fs::symlink_metadata(&dest)
            .is_ok_and(|m| m.file_type().is_file() && m.len() == f.size_bytes)
            && verify_file_sha256(&dest, f.sha256).unwrap_or(false)
        {
            continue;
        }
        let part = dest.with_extension(format!(
            "{}.part",
            dest.extension().and_then(|e| e.to_str()).unwrap_or("bin")
        ));
        let resp = client
            .get(f.url)
            .send()
            .await
            .map_err(|e| format!("download failed for `{}`: {e}", f.rel_path))?;
        if !resp.status().is_success() {
            return Err(format!(
                "download HTTP {} for `{}`",
                resp.status(),
                f.rel_path
            ));
        }
        let mut out =
            File::create(&part).map_err(|e| format!("failed to create temp file: {e}"))?;
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    drop(out);
                    let _ = fs::remove_file(&part);
                    return Err(format!("stream failed for `{}`: {e}", f.rel_path));
                }
            };
            total = total.saturating_add(bytes.len() as u64);
            if total > f.size_bytes {
                drop(out);
                let _ = fs::remove_file(&part);
                return Err(format!(
                    "size overflow for `{}` (expected {} bytes)",
                    f.rel_path, f.size_bytes
                ));
            }
            hasher.update(&bytes);
            if let Err(e) = out.write_all(&bytes) {
                drop(out);
                let _ = fs::remove_file(&part);
                return Err(format!("write failed for `{}`: {e}", f.rel_path));
            }
        }
        out.flush().map_err(|e| format!("flush failed: {e}"))?;
        drop(out);

        if total != f.size_bytes {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "incomplete download for `{}` ({total}/{} bytes)",
                f.rel_path, f.size_bytes
            ));
        }
        let got = hasher.finalize_hex();
        if !got.eq_ignore_ascii_case(f.sha256) {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "SHA-256 mismatch for `{}` (expected {}, got {got})",
                f.rel_path, f.sha256
            ));
        }
        if dest.exists() {
            let _ = fs::remove_file(&dest);
        }
        fs::rename(&part, &dest).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("atomic rename failed for `{}`: {e}", f.rel_path)
        })?;
    }
    safe_model_path(models_dir, spec.filename)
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
    fn catalog_pins_valid_immutable_huggingface_urls_and_sha256s() {
        for spec in SPEECH_MODEL_CATALOG {
            assert!(!spec.files.is_empty(), "{} missing files", spec.id);
            for f in spec.files {
                assert!(
                    f.url.starts_with("https://huggingface.co/"),
                    "bad url: {}",
                    f.url
                );
                assert!(
                    !f.url.contains("/resolve/main/"),
                    "mutable main ref forbidden: {}",
                    f.url
                );
                assert!(f.size_bytes > 0);
                assert_eq!(f.sha256.len(), 64);
                assert!(
                    f.sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                );
            }
            assert_eq!(spec.expected_sha256, Some(spec.files[0].sha256));
        }
    }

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

        // Partial/wrong-size file must NOT report installed.
        let entries = list_local_speech_models(&dir);
        assert!(
            entries
                .iter()
                .any(|e| e.spec.id == "whisper:small" && !e.installed)
        );
        assert!(remove_local_speech_model(&dir, "../etc/passwd").is_err());
        assert!(remove_local_speech_model(&dir, "whisper:small").unwrap());
        assert!(!remove_local_speech_model(&dir, "whisper:small").unwrap());
        let _ = fs::remove_dir_all(&dir);
    }
}
