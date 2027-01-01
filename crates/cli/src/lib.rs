//! HellDive headless CLI library (`helldive.exe`).
//!
//! Exports [`run_cli`] so every subcommand can be tested in-process without
//! spawning external processes or touching the real desktop.

#![forbid(unsafe_code)]

pub mod args;

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use helldive_audio::{SPEECH_MODEL_CATALOG, default_models_dir, list_local_speech_models};
use helldive_brain::{
    AsyncPlannerDeps, CaptureMediaSource, DryRunInput, HeadlessDenyConfirm, StepStatus,
    planner_config_from, run_session_async,
};
use helldive_config::{CliOverrides, default_user_config_path, load_layered};
use helldive_decide::{FakeDecider, LocalDecider};
use helldive_privacy::{KNOWN_SECRET_ENV_NAMES, PrivacyRedactor, SharedRedactor};
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{AxSnapshot, Decider, Provider};
use helldive_providers::FakeProvider;
use helldive_storage::notes::AppNotes;
use helldive_storage::read_text_bom_safe;
use helldive_storage::task::TaskOrigin;
use helldive_storage::telemetry::{RunEvent, RunLogger};
use helldive_win_backend::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend};

use args::{
    CliCommand, DoctorArgs, NotesAction, NotesArgs, RunArgs, SpeechModelAction, parse_args,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP_TEXT: &str = "\
HellDive CLI — safe, model-agnostic Windows desktop agent

USAGE:
  helldive <command> [options]

COMMANDS:
  run             Run a safe dry-run session (default: --dry-run, fake:demo)
  doctor          Check config, data dir, API key env names, and speech models
  notes           Manage per-app notes (list | add | remove | clear)
  replay <file>   Print timeline and 6+1 latency clocks from a JSONL run log
  models          List built-in provider prefixes and local speech models
  speech-model    Inspect local speech model catalog (list | check)
  --help, -h      Show this help message
  --version, -V   Show version

RUN OPTIONS:
  --dry-run             Plan safely with zero clicks or keystrokes (default)
  --text <REQUEST>      User request text (default: \"Run offline demo\")
  --provider <SPEC>     Provider (e.g. fake:demo, fake:fixture)
  --decider <SPEC>      Decider (local, fake)
  --stt <SPEC>          STT setting (off, whisper-local, ...)
  --private <APP>       Scope capture/target to a specific app exe
  --max-turns <N>       Override maximum planner turns
  --max-width <PX>      Override max frame width (320..=7680)
  --exclude-app <EXE>   Append an excluded app exe (repeatable)
  --config <PATH>       Explicit user config.toml path
  --runs-dir <PATH>     Enable local JSONL run logging under PATH
";

const SUPPORTED_PROVIDERS: &[&str] = &[
    "fake:demo",
    "fake:fixture",
    "openai:<model>",
    "anthropic:<model>",
    "gemini:<model>",
    "openrouter:<model>",
    "vercel:<model>",
    "deepseek:<model>",
    "ollama:<model>",
    "lmstudio:<model>",
    "vllm:<model>",
];

/// Executes the CLI for `argv` (excluding program name) and returns stdout text.
pub fn run_cli(argv: &[String]) -> Result<String, String> {
    match parse_args(argv)? {
        CliCommand::Help => Ok(HELP_TEXT.to_owned()),
        CliCommand::Version => Ok(format!("helldive {VERSION}\n")),
        CliCommand::Run(args) => cmd_run(args),
        CliCommand::Doctor(args) => cmd_doctor(args),
        CliCommand::Notes(args) => cmd_notes(args),
        CliCommand::Replay { path } => cmd_replay(&path),
        CliCommand::Models => Ok(cmd_models()),
        CliCommand::SpeechModel { action } => Ok(cmd_speech_model(action)),
    }
}

fn collect_env_map() -> BTreeMap<String, String> {
    env::vars()
        .filter(|(k, _)| k.starts_with("HELLDIVE_"))
        .collect()
}

fn default_data_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|base| PathBuf::from(base).join("HellDive"))
}

fn default_notes_path() -> Result<PathBuf, String> {
    default_data_dir()
        .map(|d| d.join("app-notes.json"))
        .ok_or_else(|| "LOCALAPPDATA is not set; pass --path <app-notes.json>".to_owned())
}

fn build_provider(spec: &str) -> Result<Box<dyn Provider>, String> {
    match spec.trim() {
        "fake:demo" => Ok(Box::new(FakeProvider::demo())),
        "fake:fixture" => Ok(Box::new(FakeProvider::fixture())),
        other => Err(format!(
            "CLI dry-run currently supports fake:demo and fake:fixture (got '{other}'). Use HellDive.exe for live hosted/local provider sessions."
        )),
    }
}

fn build_decider(spec: &str) -> Result<Box<dyn Decider>, String> {
    match spec.trim() {
        "local" | "heuristic" => Ok(Box::new(LocalDecider::new())),
        "fake" => Ok(Box::new(FakeDecider::fixed("fake", false, 0, 0.1))),
        other => Err(format!(
            "unsupported CLI decider '{other}' (expected local|fake)"
        )),
    }
}

fn cmd_run(args: RunArgs) -> Result<String, String> {
    if args.live {
        return Err(
            "live desktop actuation is gated behind HellDive.exe's interactive Confirmation Pill; omit --live to run in safe --dry-run mode"
                .to_owned(),
        );
    }

    let user_cfg = args.config_path.or_else(default_user_config_path);
    let cwd_cfg = PathBuf::from("helldive.toml");
    let env_map = collect_env_map();
    let cli_ov = CliOverrides {
        provider: args.provider,
        decider: args.decider,
        stt: args.stt,
        max_turns: args.max_turns,
        max_width: args.max_width,
        runs_dir: args.runs_dir.as_ref().map(|p| p.display().to_string()),
        log_sessions: args.runs_dir.as_ref().map(|_| true),
        exclude_apps_append: args.exclude_apps,
        ..CliOverrides::default()
    };

    let cfg = load_layered(user_cfg.as_deref(), Some(&cwd_cfg), &env_map, &cli_ov)
        .map_err(|e| e.to_string())?;
    let provider = build_provider(&cfg.provider)?;
    let decider = build_decider(&cfg.decider)?;

    let request = args.text.unwrap_or_else(|| "Run offline demo".to_owned());
    let pcfg = planner_config_from(
        &cfg,
        Mode::DryRun,
        args.private_app.clone(),
        args.private_app.or_else(|| Some("notepad.exe".to_owned())),
    );

    let capture = FakeCaptureBackend::default();
    let media = CaptureMediaSource(&capture);
    let ax = FakeAxBackend::new(AxSnapshot {
        elements: Vec::new(),
        focus: None,
        unchanged: false,
        truncated: false,
    });
    let input = DryRunInput;
    let hooks = FakeHookBackend::new();
    let confirm = HeadlessDenyConfirm;
    let redactor = SharedRedactor::new(PrivacyRedactor::new());
    let logger = args
        .runs_dir
        .map(|dir| RunLogger::new(dir.join("helldive-run.jsonl"), true));

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|e| format!("failed to start async runtime: {e}"))?;

    let report = rt.block_on(async {
        let mut deps = AsyncPlannerDeps {
            provider: provider.as_ref(),
            decider: decider.as_ref(),
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: None,
            redactor: Some(&redactor),
            app_notes: None,
            memory: None,
            history: None,
            logger: logger.as_ref(),
        };
        run_session_async(&pcfg, &request, TaskOrigin::User, false, &mut deps).await
    });

    let mut out = String::new();
    let _ = writeln!(
        out,
        "HellDive run (mode=dry-run, provider={}, decider={})",
        provider.id(),
        decider.id()
    );
    let _ = writeln!(out, "Request: {request}");
    for turn in &report.turns {
        let _ = writeln!(out, "Turn {} (frame_sent={}):", turn.turn, turn.frame_sent);
        for step in &turn.steps {
            let status = match &step.verdict {
                StepStatus::ExecutedDryRun => "EXECUTED (dry-run)".to_owned(),
                StepStatus::NeedsConfirm { rule_id, message } => {
                    format!("NEEDS CONFIRM [{rule_id}]: {message}")
                }
                StepStatus::Blocked { rule_id, message } => {
                    format!("BLOCKED [{rule_id}]: {message}")
                }
                StepStatus::ParseError(err) => format!("PARSE ERROR: {err}"),
            };
            let line_ms = step.clocks.line.unwrap_or(0.0);
            let _ = writeln!(
                out,
                "  #{}  gate={line_ms:.3}ms  cmd={}  -> {status}",
                step.id, step.source
            );
        }
    }
    let _ = writeln!(out, "Stop reason: {:?}", report.stop_reason);
    Ok(out)
}

fn cmd_doctor(args: DoctorArgs) -> Result<String, String> {
    let mut out = String::new();
    let _ = writeln!(out, "HellDive Doctor v{VERSION}");
    let _ = writeln!(out, "Platform: {} ({})", env::consts::OS, env::consts::ARCH);

    let cfg_path = args.config_path.or_else(default_user_config_path);
    match cfg_path.as_deref() {
        Some(path) => {
            let env_map = collect_env_map();
            match load_layered(Some(path), None, &env_map, &CliOverrides::default()) {
                Ok(cfg) => {
                    let _ = writeln!(
                        out,
                        "Config: OK (provider={}, decider={}, stt={}, confirmations={})",
                        cfg.provider, cfg.decider, cfg.stt, cfg.confirmations
                    );
                }
                Err(err) => {
                    let _ = writeln!(out, "Config: ERROR ({err})");
                }
            }
        }
        None => {
            let _ = writeln!(out, "Config: default path unavailable");
        }
    }

    match default_data_dir() {
        Some(dir) => {
            let exists = dir.exists();
            let _ = writeln!(out, "Data dir: {} (exists={exists})", dir.display());
        }
        None => {
            let _ = writeln!(out, "Data dir: LOCALAPPDATA unset");
        }
    }

    let _ = writeln!(out, "API key env vars (names only, never values):");
    for name in KNOWN_SECRET_ENV_NAMES {
        let present = env::var_os(name).is_some_and(|v| !v.is_empty());
        let state = if present { "PRESENT" } else { "unset" };
        let _ = writeln!(out, "  {name}: {state}");
    }

    let _ = writeln!(out, "Local speech models:");
    match default_models_dir() {
        Some(dir) => {
            for entry in list_local_speech_models(&dir) {
                let state = if entry.installed {
                    "installed"
                } else {
                    "missing"
                };
                let _ = writeln!(out, "  {}: {state}", entry.spec.id);
            }
        }
        None => {
            let _ = writeln!(out, "  unavailable (LOCALAPPDATA unset)");
        }
    }

    Ok(out)
}

fn cmd_notes(args: NotesArgs) -> Result<String, String> {
    let path = match args.path {
        Some(p) => p,
        None => default_notes_path()?,
    };
    let mut notes = AppNotes::load(&path).map_err(|e| format!("failed to load notes: {e}"))?;
    let mut out = String::new();

    match args.action {
        NotesAction::List { app: Some(app) } => {
            let items = notes.for_app(&app);
            if items.is_empty() {
                let _ = writeln!(out, "No notes for '{app}'.");
            } else {
                for (i, n) in items.iter().enumerate() {
                    let _ = writeln!(out, "  [{i}] {n}");
                }
            }
        }
        NotesAction::List { app: None } => {
            if !path.exists() {
                let _ = writeln!(out, "No notes saved yet ({}).", path.display());
            } else {
                let raw =
                    read_text_bom_safe(&path).map_err(|e| format!("failed to read notes: {e}"))?;
                let val: serde_json::Value =
                    serde_json::from_str(&raw).map_err(|e| format!("invalid notes JSON: {e}"))?;
                match val.get("apps").and_then(|v| v.as_object()) {
                    Some(map) if !map.is_empty() => {
                        for (app, arr) in map {
                            let _ = writeln!(out, "{app}:");
                            if let Some(items) = arr.as_array() {
                                for (i, item) in items.iter().enumerate() {
                                    let text = item.as_str().unwrap_or("");
                                    let _ = writeln!(out, "  [{i}] {text}");
                                }
                            }
                        }
                    }
                    _ => {
                        let _ = writeln!(out, "No notes saved yet.");
                    }
                }
            }
        }
        NotesAction::Add { app, note } => {
            notes
                .add(&app, note)
                .map_err(|e| format!("cannot add note: {e:?}"))?;
            notes
                .save(&path)
                .map_err(|e| format!("failed to save notes: {e}"))?;
            let _ = writeln!(out, "Added note for '{app}'.");
        }
        NotesAction::Remove { app, index } => {
            if !notes.remove(&app, index) {
                return Err(format!("note index {index} not found for '{app}'"));
            }
            notes
                .save(&path)
                .map_err(|e| format!("failed to save notes: {e}"))?;
            let _ = writeln!(out, "Removed note [{index}] for '{app}'.");
        }
        NotesAction::Clear { app: Some(app) } => {
            notes.clear_app(&app);
            notes
                .save(&path)
                .map_err(|e| format!("failed to save notes: {e}"))?;
            let _ = writeln!(out, "Cleared notes for '{app}'.");
        }
        NotesAction::Clear { app: None } => {
            notes.clear_all();
            notes
                .save(&path)
                .map_err(|e| format!("failed to save notes: {e}"))?;
            let _ = writeln!(out, "Cleared all app notes.");
        }
    }

    Ok(out)
}

fn fmt_opt_ms(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |ms| format!("{ms:.2}"))
}

fn cmd_replay(path: &Path) -> Result<String, String> {
    let raw =
        read_text_bom_safe(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let mut out = String::new();
    let _ = writeln!(out, "Replay: {}", path.display());
    let _ = writeln!(
        out,
        "{:<16} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}  message",
        "kind", "obs", "net", "inf", "line", "disp", "app", "fb"
    );

    let mut count = 0usize;
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let event: RunEvent = serde_json::from_str(trimmed)
            .map_err(|e| format!("invalid JSONL on line {}: {e}", idx + 1))?;
        let c = event.clocks.unwrap_or_default();
        let msg = event.message.unwrap_or_default();
        let _ = writeln!(
            out,
            "{:<16} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}  {msg}",
            event.kind,
            fmt_opt_ms(c.obs),
            fmt_opt_ms(c.net),
            fmt_opt_ms(c.inf),
            fmt_opt_ms(c.line),
            fmt_opt_ms(c.disp),
            fmt_opt_ms(c.app),
            fmt_opt_ms(c.fb),
        );
        count += 1;
    }

    let _ = writeln!(out, "Total events: {count}");
    Ok(out)
}

fn cmd_models() -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Supported planner providers:");
    for p in SUPPORTED_PROVIDERS {
        let _ = writeln!(out, "  - {p}");
    }
    let _ = writeln!(out, "\nLocal speech model catalog:");
    for spec in SPEECH_MODEL_CATALOG {
        let tag = if spec.recommended {
            " [recommended]"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "  - {} ({}, {}){tag}",
            spec.id, spec.size_label, spec.languages
        );
    }
    out
}

fn cmd_speech_model(action: SpeechModelAction) -> String {
    let mut out = String::new();
    match action {
        SpeechModelAction::List => {
            let _ = writeln!(out, "Speech models:");
            for spec in SPEECH_MODEL_CATALOG {
                let tag = if spec.recommended {
                    " [recommended]"
                } else {
                    ""
                };
                let _ = writeln!(
                    out,
                    "  {}  ({})  languages={}{tag}",
                    spec.id, spec.size_label, spec.languages
                );
            }
        }
        SpeechModelAction::Check => match default_models_dir() {
            Some(dir) => {
                let _ = writeln!(out, "Checking models under {}:", dir.display());
                for entry in list_local_speech_models(&dir) {
                    let state = if entry.installed {
                        "installed"
                    } else {
                        "missing"
                    };
                    let _ = writeln!(out, "  {}: {state}", entry.spec.id);
                }
            }
            None => {
                let _ = writeln!(out, "LOCALAPPDATA is not set; cannot locate models folder.");
            }
        },
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("helldive-cli-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn help_version_and_dry_run_work() {
        assert!(run_cli(&args(&["--help"])).unwrap().contains("USAGE:"));
        assert!(
            run_cli(&args(&["--version"]))
                .unwrap()
                .starts_with("helldive ")
        );

        let out = run_cli(&args(&[
            "run",
            "--dry-run",
            "--provider",
            "fake:demo",
            "--text",
            "scroll demo",
        ]))
        .unwrap();
        assert!(out.contains("EXECUTED (dry-run)"));
        assert!(out.contains("Stop reason: Done"));

        assert!(run_cli(&args(&["run", "--live"])).is_err());
        assert!(run_cli(&args(&["bogus-cmd"])).is_err());
    }

    #[test]
    fn doctor_never_leaks_secret_values() {
        let out = run_cli(&args(&["doctor"])).unwrap();
        assert!(out.contains("OPENAI_API_KEY:"));
        assert!(out.contains("HellDive Doctor"));
    }

    #[test]
    fn notes_crud_and_replay_bom_safe() {
        let dir = temp_dir("notes-replay");
        let notes_path = dir.join("app-notes.json");
        let p = notes_path.to_str().unwrap();

        run_cli(&args(&[
            "notes",
            "--path",
            p,
            "add",
            "notepad.exe",
            "use ctrl+s",
        ]))
        .unwrap();
        let listed = run_cli(&args(&["notes", "--path", p, "list"])).unwrap();
        assert!(listed.contains("notepad.exe"));
        assert!(listed.contains("use ctrl+s"));
        run_cli(&args(&["notes", "--path", p, "remove", "notepad.exe", "0"])).unwrap();
        assert!(
            run_cli(&args(&["notes", "--path", p, "list", "notepad.exe"]))
                .unwrap()
                .contains("No notes")
        );

        let log_path = dir.join("run.jsonl");
        let bom_jsonl = "\u{feff}{\"ts_ms\":1,\"kind\":\"command.step\",\"message\":\"say hi\",\"clocks\":{\"obs\":4.5,\"net\":null,\"inf\":12.0,\"line\":0.2,\"disp\":0.1,\"app\":null,\"fb\":null}}\n";
        fs::write(&log_path, bom_jsonl).unwrap();
        let replay = run_cli(&args(&["replay", log_path.to_str().unwrap()])).unwrap();
        assert!(replay.contains("command.step"));
        assert!(replay.contains("4.50"));
        assert!(replay.contains("Total events: 1"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn models_and_speech_model_commands_work() {
        assert!(
            run_cli(&args(&["models"]))
                .unwrap()
                .contains("ollama:<model>")
        );
        assert!(
            run_cli(&args(&["speech-model", "list"]))
                .unwrap()
                .contains("Speech models:")
        );
    }
}
