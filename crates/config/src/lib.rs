//! Layered configuration loading and validation for HellDive.
//!
//! Precedence (lowest -> highest):
//! 1. Built-in safe defaults (`dry-run` / confirmations on / `local` decider)
//! 2. User config (`%APPDATA%\HellDive\config.toml`, or `~/.config/helldive/config.toml`)
//! 3. Project/CWD config (`.\helldive.toml`) — **untrusted**: blocked from
//!    overriding keys in [`CWD_CONFIG_UNTRUSTED`] (and any `risk_*` / `dexter_*`
//!    prefix), and can only *append* to `exclude_apps`, never remove entries
//! 4. `HELLDIVE_*` environment variables
//! 5. CLI flag overrides ([`CliOverrides`])
//!
//! Security rules:
//! - Strips a leading UTF-8 BOM (reusing `helldive_storage::strip_bom`).
//! - Rejects non-regular files (directories/devices/named pipes) and files > 1 MB.
//! - Strict typing: distinguishes `bool` vs `int`, rejects non-finite floats,
//!   blank paths, and invalid ranges.
//! - Never stores secret values — `[key_envs]` holds environment variable *names*
//!   only, and [`Config::public_dict`] exposes only non-secret settings and env
//!   var names.

#![forbid(unsafe_code)]

pub mod url_guard;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use helldive_storage::strip_bom;
use serde::{Deserialize, Serialize};
use toml::Value;

pub use url_guard::{
    ALLOW_CLEARTEXT_ENV, is_loopback_host, should_bypass_proxy, validate_base_url, validate_ws_url,
};

/// Maximum accepted config file size (1 MiB).
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Keys that an untrusted CWD `.\helldive.toml` is **never** allowed to set.
pub const CWD_CONFIG_UNTRUSTED: &[&str] = &[
    "base_urls",
    "keys",
    "key_envs",
    "provider",
    "decider",
    "allowed_providers",
    "allowed_deciders",
    "risk_threshold",
    "risk_timeout_s",
    "risk_fast_path",
    "confirmations",
    "drive_allowed",
    "pointer",
    "dexter_url",
    "dexter_key_env",
    "codex_bin",
    "stt",
    "stt_early",
    "live_provider",
    "grounder",
    "data_dir",
    "runs_dir",
    "log_sessions",
    "display",
    "pointer_guard_box",
    "app_notes",
    "reasoning_effort",
];

/// Early speech-to-text mode (`auto` runs early STT only for local models).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SttEarly {
    #[default]
    Auto,
    On,
    Off,
}

impl SttEarly {
    fn parse(raw: &str) -> Result<Self, ConfigError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            other => Err(ConfigError::InvalidValue {
                key: "stt_early".to_owned(),
                message: format!("expected auto|on|off, got '{other}'"),
            }),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// Optional CLI flag overrides applied last in the layered config stack.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CliOverrides {
    pub provider: Option<String>,
    pub decider: Option<String>,
    pub stt: Option<String>,
    pub stt_early: Option<SttEarly>,
    pub max_turns: Option<u32>,
    pub fps: Option<f64>,
    pub max_width: Option<u32>,
    pub display: Option<u32>,
    pub data_dir: Option<String>,
    pub runs_dir: Option<String>,
    pub log_sessions: Option<bool>,
    pub exclude_apps_append: Vec<String>,
}

/// Validated HellDive runtime configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub provider: String,
    pub decider: String,
    pub stt: String,
    pub stt_early: SttEarly,
    pub stt_language: String,
    pub live_provider: Option<String>,
    pub grounder: Option<String>,
    pub codex_bin: Option<String>,
    pub reasoning_effort: Option<String>,
    pub base_urls: BTreeMap<String, String>,
    /// Map from vendor name -> environment variable **name** (never secret values).
    pub key_envs: BTreeMap<String, String>,
    pub allowed_providers: Vec<String>,
    pub allowed_deciders: Vec<String>,
    pub confirmations: bool,
    pub drive_allowed: bool,
    pub app_notes: bool,
    pub risk_threshold: f64,
    pub risk_timeout_s: f64,
    pub risk_fast_path: bool,
    pub pointer: bool,
    pub dexter_url: Option<String>,
    pub dexter_key_env: Option<String>,
    pub pointer_guard_box: Option<[f64; 4]>,
    pub ring_size: usize,
    pub max_turns: u32,
    pub frames_per_turn: usize,
    pub fps: f64,
    pub max_width: u32,
    pub display: Option<u32>,
    pub data_dir: Option<String>,
    pub runs_dir: Option<String>,
    pub log_sessions: bool,
    pub exclude_apps: Vec<String>,
    pub allow_cleartext_base_url: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "fake:demo".to_owned(),
            decider: "local".to_owned(),
            stt: "off".to_owned(),
            stt_early: SttEarly::Auto,
            stt_language: String::new(),
            live_provider: None,
            grounder: None,
            codex_bin: None,
            reasoning_effort: None,
            base_urls: BTreeMap::new(),
            key_envs: BTreeMap::new(),
            allowed_providers: Vec::new(),
            allowed_deciders: Vec::new(),
            confirmations: true,
            drive_allowed: false,
            app_notes: true,
            risk_threshold: 0.6,
            risk_timeout_s: 2.5,
            risk_fast_path: false,
            pointer: false,
            dexter_url: None,
            dexter_key_env: None,
            pointer_guard_box: None,
            ring_size: 8,
            max_turns: 6,
            frames_per_turn: 1,
            fps: 4.0,
            max_width: 1280,
            display: None,
            data_dir: None,
            runs_dir: None,
            log_sessions: false,
            exclude_apps: Vec::new(),
            allow_cleartext_base_url: false,
        }
    }
}

impl Config {
    /// Returns a safe view of active settings with **env var names only**
    /// (never reads or exposes API key values).
    #[must_use]
    pub fn public_dict(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        map.insert("provider".to_owned(), self.provider.clone());
        map.insert("decider".to_owned(), self.decider.clone());
        map.insert("stt".to_owned(), self.stt.clone());
        map.insert("stt_early".to_owned(), self.stt_early.as_str().to_owned());
        map.insert("stt_language".to_owned(), self.stt_language.clone());
        map.insert("confirmations".to_owned(), self.confirmations.to_string());
        map.insert("drive_allowed".to_owned(), self.drive_allowed.to_string());
        map.insert("app_notes".to_owned(), self.app_notes.to_string());
        map.insert("risk_threshold".to_owned(), self.risk_threshold.to_string());
        map.insert("risk_timeout_s".to_owned(), self.risk_timeout_s.to_string());
        map.insert("risk_fast_path".to_owned(), self.risk_fast_path.to_string());
        map.insert("ring_size".to_owned(), self.ring_size.to_string());
        map.insert("max_turns".to_owned(), self.max_turns.to_string());
        map.insert(
            "frames_per_turn".to_owned(),
            self.frames_per_turn.to_string(),
        );
        map.insert("fps".to_owned(), self.fps.to_string());
        map.insert("max_width".to_owned(), self.max_width.to_string());
        map.insert("log_sessions".to_owned(), self.log_sessions.to_string());
        map.insert("exclude_apps".to_owned(), self.exclude_apps.join(","));
        for (vendor, env_name) in &self.key_envs {
            map.insert(format!("key_env.{vendor}"), env_name.clone());
        }
        if let Some(dexter_env) = &self.dexter_key_env {
            map.insert("dexter_key_env".to_owned(), dexter_env.clone());
        }
        for (vendor, url) in &self.base_urls {
            map.insert(format!("base_url.{vendor}"), url.clone());
        }
        map
    }

    /// Validates cross-field invariants and all base/WebSocket URLs.
    pub fn validate(&mut self) -> Result<(), ConfigError> {
        for (field, val) in [
            ("provider", self.provider.as_str()),
            ("decider", self.decider.as_str()),
            ("stt", self.stt.as_str()),
        ] {
            if val.trim().is_empty() {
                return Err(invalid(field, "must not be blank"));
            }
        }
        if self.ring_size < 1 {
            return Err(invalid("ring_size", "must be >= 1"));
        }
        if self.frames_per_turn < 1 {
            return Err(invalid("frames_per_turn", "must be >= 1"));
        }
        if !self.fps.is_finite() || self.fps <= 0.0 {
            return Err(invalid("fps", "must be a finite number > 0"));
        }
        if !self.risk_threshold.is_finite() || !(0.0..=1.0).contains(&self.risk_threshold) {
            return Err(invalid("risk_threshold", "must be between 0.0 and 1.0"));
        }
        if !self.risk_timeout_s.is_finite() || self.risk_timeout_s <= 0.0 {
            return Err(invalid("risk_timeout_s", "must be a finite number > 0"));
        }
        if !(320..=7680).contains(&self.max_width) {
            return Err(invalid("max_width", "must be between 320 and 7680"));
        }
        if let Some(coords) = self.pointer_guard_box
            && !coords.iter().all(|c| c.is_finite())
        {
            return Err(invalid("pointer_guard_box", "coordinates must be finite"));
        }
        for (field, val) in [("data_dir", &self.data_dir), ("runs_dir", &self.runs_dir)] {
            if let Some(p) = val
                && p.trim().is_empty()
            {
                return Err(invalid(field, "path must not be blank"));
            }
        }
        for exe in &self.exclude_apps {
            if exe.trim().is_empty() {
                return Err(invalid("exclude_apps", "entries must not be blank"));
            }
        }
        for (vendor, env_name) in &self.key_envs {
            if vendor.trim().is_empty() || !is_valid_env_name(env_name) {
                return Err(invalid(
                    "key_envs",
                    "vendor and env var name must be non-blank (no whitespace, control chars, or `=`)",
                ));
            }
        }
        if let Some(dexter_env) = &self.dexter_key_env
            && !is_valid_env_name(dexter_env)
        {
            return Err(invalid(
                "dexter_key_env",
                "env var name must be non-blank (no whitespace, control chars, or `=`)",
            ));
        }

        if let Some(ref dexter_url) = self.dexter_url {
            let clean = validate_ws_url(dexter_url, self.allow_cleartext_base_url)
                .map_err(|msg| invalid("dexter_url", &msg))?;
            self.dexter_url = Some(clean);
        }

        let mut cleaned_urls = BTreeMap::new();
        for (vendor, url) in &self.base_urls {
            let clean = validate_base_url(url, self.allow_cleartext_base_url)
                .map_err(|msg| invalid(&format!("base_urls.{vendor}"), &msg))?;
            cleaned_urls.insert(vendor.clone(), clean);
        }
        self.base_urls = cleaned_urls;

        Ok(())
    }
}

/// Errors produced while reading, merging, or validating configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    NotRegularFile(String),
    FileTooLarge { path: String, bytes: u64 },
    Io { path: String, message: String },
    ParseToml { path: String, message: String },
    UntrustedCwdKey { key: String },
    UnknownKey { key: String },
    InvalidValue { key: String, message: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRegularFile(path) => {
                write!(f, "config path is not a regular file: {path}")
            }
            Self::FileTooLarge { path, bytes } => {
                write!(
                    f,
                    "config file exceeds {MAX_CONFIG_BYTES} bytes ({bytes}): {path}"
                )
            }
            Self::Io { path, message } => write!(f, "failed to read config {path}: {message}"),
            Self::ParseToml { path, message } => {
                write!(f, "invalid TOML in {path}: {message}")
            }
            Self::UntrustedCwdKey { key } => {
                write!(f, "refusing untrusted key '{key}' in CWD helldive.toml")
            }
            Self::UnknownKey { key } => write!(f, "unknown config key '{key}'"),
            Self::InvalidValue { key, message } => {
                write!(f, "invalid config value for '{key}': {message}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Loads layered config from optional user file, optional untrusted CWD file,
/// environment map, and CLI overrides.
pub fn load_layered(
    user_path: Option<&Path>,
    cwd_path: Option<&Path>,
    env: &BTreeMap<String, String>,
    cli: &CliOverrides,
) -> Result<Config, ConfigError> {
    let mut cfg = Config::default();

    if let Some(path) = user_path
        && path.exists()
    {
        let text = read_config_file(path)?;
        apply_toml(&mut cfg, &path.display().to_string(), &text, false)?;
    }

    if let Some(path) = cwd_path
        && path.exists()
    {
        let text = read_config_file(path)?;
        apply_toml(&mut cfg, &path.display().to_string(), &text, true)?;
    }

    apply_env(&mut cfg, env)?;
    apply_cli(&mut cfg, cli)?;
    cfg.validate()?;
    Ok(cfg)
}

/// Reads a regular TOML config file (<= 1 MB) and strips any leading UTF-8 BOM.
pub fn read_config_file(path: &Path) -> Result<String, ConfigError> {
    let display = path.display().to_string();
    // Check path metadata first so directories yield `NotRegularFile` on Windows
    // (where `File::open` on a directory fails with access denied).
    let path_meta = fs::metadata(path).map_err(|e| ConfigError::Io {
        path: display.clone(),
        message: e.to_string(),
    })?;
    if !path_meta.is_file() {
        return Err(ConfigError::NotRegularFile(display));
    }
    let file = fs::File::open(path).map_err(|e| ConfigError::Io {
        path: display.clone(),
        message: e.to_string(),
    })?;
    let meta = file.metadata().map_err(|e| ConfigError::Io {
        path: display.clone(),
        message: e.to_string(),
    })?;
    if !meta.is_file() {
        return Err(ConfigError::NotRegularFile(display));
    }
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(ConfigError::FileTooLarge {
            path: display,
            bytes: meta.len(),
        });
    }
    let mut buf = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| ConfigError::Io {
            path: display.clone(),
            message: e.to_string(),
        })?;
    if buf.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::FileTooLarge {
            path: display,
            bytes: buf.len() as u64,
        });
    }
    let raw = String::from_utf8(buf).map_err(|e| ConfigError::Io {
        path: display,
        message: e.to_string(),
    })?;
    Ok(strip_bom(&raw).to_owned())
}

/// Resolves the default user config path (`%APPDATA%\HellDive\config.toml` or
/// `~/.config/helldive/config.toml`).
#[must_use]
pub fn default_user_config_path() -> Option<PathBuf> {
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return Some(PathBuf::from(appdata).join("HellDive").join("config.toml"));
    }
    std::env::var("USERPROFILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("helldive")
                .join("config.toml")
        })
}

/// Reconciles a UI-selected provider spec with the `config.toml` provider.
///
/// - Empty UI choice keeps `file_provider`.
/// - Any non-empty UI choice wins (both on the same service and across
///   services) so privacy disclosure always reflects what the user picked.
#[must_use]
pub fn reconcile_provider(ui_choice: Option<&str>, file_provider: &str) -> String {
    match ui_choice.map(str::trim).filter(|s| !s.is_empty()) {
        Some(chosen) => chosen.to_owned(),
        None => file_provider.to_owned(),
    }
}

/// Applies a TOML string onto `cfg`. When `untrusted_cwd` is `true`, blocks
/// every key in [`CWD_CONFIG_UNTRUSTED`] (and `risk_*` / `dexter_*` prefixes)
/// and only *appends* new entries to `exclude_apps`.
pub fn apply_toml(
    cfg: &mut Config,
    source_label: &str,
    raw: &str,
    untrusted_cwd: bool,
) -> Result<(), ConfigError> {
    let text = strip_bom(raw);
    let table: toml::Table = toml::from_str(text).map_err(|e| ConfigError::ParseToml {
        path: source_label.to_owned(),
        message: e.to_string(),
    })?;

    let mut next = cfg.clone();
    for (key, val) in table {
        if untrusted_cwd && is_untrusted_cwd_key(&key) {
            return Err(ConfigError::UntrustedCwdKey { key });
        }
        apply_key(&mut next, &key, val, untrusted_cwd)?;
    }
    *cfg = next;

    Ok(())
}

fn is_valid_env_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '=')
}

fn is_untrusted_cwd_key(key: &str) -> bool {
    CWD_CONFIG_UNTRUSTED.contains(&key) || key.starts_with("risk_") || key.starts_with("dexter_")
}

fn apply_key(
    cfg: &mut Config,
    key: &str,
    val: Value,
    append_only_lists: bool,
) -> Result<(), ConfigError> {
    match key {
        "provider" => cfg.provider = expect_string(key, &val)?,
        "decider" => cfg.decider = expect_string(key, &val)?,
        "stt" => cfg.stt = expect_string(key, &val)?,
        "stt_early" => cfg.stt_early = SttEarly::parse(&expect_string(key, &val)?)?,
        "stt_language" => cfg.stt_language = expect_string(key, &val)?,
        "live_provider" => cfg.live_provider = Some(expect_string(key, &val)?),
        "grounder" => cfg.grounder = Some(expect_string(key, &val)?),
        "codex_bin" => cfg.codex_bin = Some(expect_string(key, &val)?),
        "reasoning_effort" => cfg.reasoning_effort = Some(expect_string(key, &val)?),
        "base_urls" => cfg.base_urls = expect_string_map(key, &val)?,
        "key_envs" | "keys" => cfg.key_envs = expect_string_map(key, &val)?,
        "allowed_providers" => cfg.allowed_providers = expect_string_vec(key, &val)?,
        "allowed_deciders" => cfg.allowed_deciders = expect_string_vec(key, &val)?,
        "confirmations" => cfg.confirmations = expect_bool(key, &val)?,
        "drive_allowed" => cfg.drive_allowed = expect_bool(key, &val)?,
        "app_notes" => cfg.app_notes = expect_bool(key, &val)?,
        "risk_threshold" => cfg.risk_threshold = expect_float(key, &val)?,
        "risk_timeout_s" => cfg.risk_timeout_s = expect_float(key, &val)?,
        "risk_fast_path" => cfg.risk_fast_path = expect_bool(key, &val)?,
        "pointer" => cfg.pointer = expect_bool(key, &val)?,
        "dexter_url" => cfg.dexter_url = Some(expect_string(key, &val)?),
        "dexter_key_env" => cfg.dexter_key_env = Some(expect_string(key, &val)?),
        "ring_size" => cfg.ring_size = expect_usize(key, &val)?,
        "max_turns" => cfg.max_turns = expect_u32(key, &val)?,
        "frames_per_turn" => cfg.frames_per_turn = expect_usize(key, &val)?,
        "fps" => cfg.fps = expect_float(key, &val)?,
        "max_width" => cfg.max_width = expect_u32(key, &val)?,
        "display" => cfg.display = Some(expect_u32(key, &val)?),
        "data_dir" => cfg.data_dir = Some(expect_string(key, &val)?),
        "runs_dir" => cfg.runs_dir = Some(expect_string(key, &val)?),
        "log_sessions" => cfg.log_sessions = expect_bool(key, &val)?,
        "exclude_apps" => {
            let items = expect_string_vec(key, &val)?;
            if append_only_lists {
                append_unique(&mut cfg.exclude_apps, &items);
            } else {
                cfg.exclude_apps = items;
            }
        }
        "pointer_guard_box" => {
            let arr = val
                .as_array()
                .ok_or_else(|| invalid(key, "expected array of 4 numbers"))?;
            if arr.len() != 4 {
                return Err(invalid(key, "expected exactly 4 numbers"));
            }
            let mut box_coords = [0.0; 4];
            for (i, v) in arr.iter().enumerate() {
                let n = expect_float(key, v)?;
                if !n.is_finite() {
                    return Err(invalid(key, "coordinates must be finite"));
                }
                box_coords[i] = n;
            }
            cfg.pointer_guard_box = Some(box_coords);
        }
        other => {
            return Err(ConfigError::UnknownKey {
                key: other.to_owned(),
            });
        }
    }
    Ok(())
}

fn apply_env(cfg: &mut Config, env: &BTreeMap<String, String>) -> Result<(), ConfigError> {
    if let Some(v) = env.get("HELLDIVE_PROVIDER") {
        cfg.provider = v.clone();
    }
    if let Some(v) = env.get("HELLDIVE_DECIDER") {
        cfg.decider = v.clone();
    }
    if let Some(v) = env.get("HELLDIVE_STT") {
        cfg.stt = v.clone();
    }
    if let Some(v) = env.get("HELLDIVE_STT_EARLY") {
        cfg.stt_early = SttEarly::parse(v)?;
    }
    if let Some(v) = env.get("HELLDIVE_STT_LANGUAGE") {
        cfg.stt_language = v.clone();
    }
    if let Some(v) = env.get("HELLDIVE_MAX_TURNS") {
        cfg.max_turns = v
            .parse::<u32>()
            .map_err(|_| invalid("HELLDIVE_MAX_TURNS", "expected unsigned integer"))?;
    }
    if let Some(v) = env.get("HELLDIVE_FPS") {
        cfg.fps = v
            .parse::<f64>()
            .map_err(|_| invalid("HELLDIVE_FPS", "expected finite float"))?;
    }
    if let Some(v) = env.get("HELLDIVE_MAX_WIDTH") {
        cfg.max_width = v
            .parse::<u32>()
            .map_err(|_| invalid("HELLDIVE_MAX_WIDTH", "expected unsigned integer"))?;
    }
    if let Some(v) = env.get("HELLDIVE_DATA_DIR") {
        cfg.data_dir = Some(v.clone());
    }
    if let Some(v) = env.get("HELLDIVE_RUNS_DIR") {
        cfg.runs_dir = Some(v.clone());
    }
    if let Some(v) = env.get("HELLDIVE_LOG_SESSIONS") {
        cfg.log_sessions = parse_env_bool("HELLDIVE_LOG_SESSIONS", v)?;
    }
    if let Some(v) = env.get(ALLOW_CLEARTEXT_ENV) {
        cfg.allow_cleartext_base_url = v.trim() == "1";
    }
    Ok(())
}

fn apply_cli(cfg: &mut Config, cli: &CliOverrides) -> Result<(), ConfigError> {
    if let Some(v) = &cli.provider {
        cfg.provider = v.clone();
    }
    if let Some(v) = &cli.decider {
        cfg.decider = v.clone();
    }
    if let Some(v) = &cli.stt {
        cfg.stt = v.clone();
    }
    if let Some(v) = cli.stt_early {
        cfg.stt_early = v;
    }
    if let Some(v) = cli.max_turns {
        cfg.max_turns = v;
    }
    if let Some(v) = cli.fps {
        cfg.fps = v;
    }
    if let Some(v) = cli.max_width {
        cfg.max_width = v;
    }
    if let Some(v) = cli.display {
        cfg.display = Some(v);
    }
    if let Some(v) = &cli.data_dir {
        cfg.data_dir = Some(v.clone());
    }
    if let Some(v) = &cli.runs_dir {
        cfg.runs_dir = Some(v.clone());
    }
    if let Some(v) = cli.log_sessions {
        cfg.log_sessions = v;
    }
    if !cli.exclude_apps_append.is_empty() {
        append_unique(&mut cfg.exclude_apps, &cli.exclude_apps_append);
    }
    Ok(())
}

fn append_unique(target: &mut Vec<String>, extra: &[String]) {
    let mut seen: BTreeSet<String> = target.iter().map(|s| s.to_ascii_lowercase()).collect();
    for item in extra {
        let lower = item.to_ascii_lowercase();
        if seen.insert(lower) {
            target.push(item.clone());
        }
    }
}

fn expect_bool(key: &str, val: &Value) -> Result<bool, ConfigError> {
    val.as_bool()
        .ok_or_else(|| invalid(key, "expected boolean (true/false)"))
}

fn expect_string(key: &str, val: &Value) -> Result<String, ConfigError> {
    val.as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid(key, "expected string"))
}

fn expect_u32(key: &str, val: &Value) -> Result<u32, ConfigError> {
    let n = val
        .as_integer()
        .ok_or_else(|| invalid(key, "expected integer"))?;
    u32::try_from(n).map_err(|_| invalid(key, "integer out of u32 range"))
}

fn expect_usize(key: &str, val: &Value) -> Result<usize, ConfigError> {
    let n = val
        .as_integer()
        .ok_or_else(|| invalid(key, "expected integer"))?;
    usize::try_from(n).map_err(|_| invalid(key, "integer out of usize range"))
}

fn expect_float(key: &str, val: &Value) -> Result<f64, ConfigError> {
    if let Some(f) = val.as_float() {
        Ok(f)
    } else if let Some(i) = val.as_integer() {
        Ok(i as f64)
    } else {
        Err(invalid(key, "expected number"))
    }
}

fn expect_string_vec(key: &str, val: &Value) -> Result<Vec<String>, ConfigError> {
    let arr = val
        .as_array()
        .ok_or_else(|| invalid(key, "expected array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(expect_string(key, item)?);
    }
    Ok(out)
}

fn expect_string_map(key: &str, val: &Value) -> Result<BTreeMap<String, String>, ConfigError> {
    let table = val
        .as_table()
        .ok_or_else(|| invalid(key, "expected TOML table of strings"))?;
    let mut out = BTreeMap::new();
    for (k, v) in table {
        out.insert(k.clone(), expect_string(key, v)?);
    }
    Ok(out)
}

fn parse_env_bool(key: &str, raw: &str) -> Result<bool, ConfigError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => Ok(true),
        "0" | "false" | "no" => Ok(false),
        other => Err(invalid(
            key,
            &format!("expected boolean (true/false/1/0), got '{other}'"),
        )),
    }
}

fn invalid(key: &str, message: &str) -> ConfigError {
    ConfigError::InvalidValue {
        key: key.to_owned(),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("helldive-config-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_bom_prefixed_user_config_and_enforces_layer_precedence() {
        let dir = temp_dir("layers");
        let user_path = dir.join("config.toml");
        let cwd_path = dir.join("helldive.toml");

        let user_toml = "\u{feff}provider = \"openai:gpt-5\"\nmax_turns = 8\nexclude_apps = [\"KeepassXC.exe\"]\n[key_envs]\nopenai = \"OPENAI_API_KEY\"\n[base_urls]\nollama = \"http://127.0.0.1:11434/\"\n";
        let cwd_toml = "max_turns = 4\nexclude_apps = [\"keepassxc.exe\", \"CustomVault.exe\"]\n";
        fs::write(&user_path, user_toml).unwrap();
        fs::write(&cwd_path, cwd_toml).unwrap();

        let mut env = BTreeMap::new();
        env.insert("HELLDIVE_MAX_TURNS".to_owned(), "5".to_owned());
        let cli = CliOverrides {
            max_turns: Some(3),
            ..CliOverrides::default()
        };

        let cfg = load_layered(Some(&user_path), Some(&cwd_path), &env, &cli).unwrap();
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(cfg.provider, "openai:gpt-5");
        assert_eq!(cfg.max_turns, 3);
        assert_eq!(cfg.exclude_apps, vec!["KeepassXC.exe", "CustomVault.exe"]);
        assert_eq!(
            cfg.base_urls.get("ollama").map(String::as_str),
            Some("http://127.0.0.1:11434")
        );

        let public = cfg.public_dict();
        assert_eq!(
            public.get("key_env.openai").map(String::as_str),
            Some("OPENAI_API_KEY")
        );
    }

    #[test]
    fn blocks_every_untrusted_cwd_key() {
        for key in CWD_CONFIG_UNTRUSTED {
            let mut cfg = Config::default();
            let snippet = match *key {
                "base_urls" | "keys" | "key_envs" => format!("[{key}]\nopenai = \"x\"\n"),
                "allowed_providers" | "allowed_deciders" => format!("{key} = [\"*\"]\n"),
                "confirmations" | "drive_allowed" | "app_notes" | "risk_fast_path" | "pointer"
                | "log_sessions" => format!("{key} = false\n"),
                "risk_threshold" | "risk_timeout_s" => format!("{key} = 0.1\n"),
                "display" => format!("{key} = 1\n"),
                "pointer_guard_box" => format!("{key} = [0, 0, 10, 10]\n"),
                _ => format!("{key} = \"evil\"\n"),
            };
            let err = apply_toml(&mut cfg, "helldive.toml", &snippet, true).unwrap_err();
            assert_eq!(
                err,
                ConfigError::UntrustedCwdKey {
                    key: (*key).to_owned()
                }
            );
        }
    }

    #[test]
    fn rejects_wrong_types_bad_ranges_and_non_regular_files() {
        let mut cfg = Config::default();
        assert!(apply_toml(&mut cfg, "c.toml", "confirmations = 1\n", false).is_err());
        assert!(apply_toml(&mut cfg, "c.toml", "max_turns = true\n", false).is_err());
        assert!(apply_toml(&mut cfg, "c.toml", "stt_early = \"maybe\"\n", false).is_err());
        assert!(apply_toml(&mut cfg, "c.toml", "bogus_key = 42\n", false).is_err());

        let mut bad_ring = Config {
            ring_size: 0,
            ..Config::default()
        };
        assert!(bad_ring.validate().is_err());

        let mut bad_url = Config::default();
        bad_url
            .base_urls
            .insert("remote".to_owned(), "http://evil.example.com".to_owned());
        assert!(bad_url.validate().is_err());

        let dir = temp_dir("dir-check");
        assert!(matches!(
            read_config_file(&dir),
            Err(ConfigError::NotRegularFile(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconciles_ui_provider_honestly() {
        assert_eq!(reconcile_provider(None, "openai:gpt-5"), "openai:gpt-5");
        assert_eq!(
            reconcile_provider(Some("  "), "openai:gpt-5"),
            "openai:gpt-5"
        );
        assert_eq!(
            reconcile_provider(Some("ollama:qwen"), "openai:gpt-5"),
            "ollama:qwen"
        );
    }

    #[test]
    fn validates_dexter_env_names_defaults_and_atomic_apply() {
        assert!(!Config::default().risk_fast_path);

        let mut cfg = Config::default();
        let err = apply_toml(
            &mut cfg,
            "helldive.toml",
            "exclude_apps = [\"Tmp.exe\"]\nconfirmations = false\n",
            true,
        )
        .unwrap_err();
        assert_eq!(
            err,
            ConfigError::UntrustedCwdKey {
                key: "confirmations".to_owned()
            }
        );
        assert!(
            cfg.exclude_apps.is_empty(),
            "rejected TOML must not partially mutate cfg"
        );

        let mut bad_dexter = Config {
            dexter_url: Some("ws://evil.example.com/ws".to_owned()),
            ..Config::default()
        };
        assert!(bad_dexter.validate().is_err());

        let mut ok_dexter = Config {
            dexter_url: Some("ws://127.0.0.1:9000/".to_owned()),
            ..Config::default()
        };
        ok_dexter.validate().expect("loopback ws ok");
        assert_eq!(ok_dexter.dexter_url.as_deref(), Some("ws://127.0.0.1:9000"));

        let mut bad_env = Config::default();
        bad_env
            .key_envs
            .insert("openai".to_owned(), "OPENAI_API_KEY=sk-oops".to_owned());
        assert!(bad_env.validate().is_err());

        let mut blank_provider = Config {
            provider: "   ".to_owned(),
            ..Config::default()
        };
        assert!(blank_provider.validate().is_err());

        let mut blank_excl = Config {
            exclude_apps: vec!["   ".to_owned()],
            ..Config::default()
        };
        assert!(blank_excl.validate().is_err());
    }
}
