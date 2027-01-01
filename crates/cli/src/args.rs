//! Strict, zero-dependency argument parser for `helldive.exe`.

use std::path::PathBuf;

/// Parsed CLI command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Help,
    Version,
    Run(RunArgs),
    Doctor(DoctorArgs),
    Notes(NotesArgs),
    Replay { path: PathBuf },
    Models,
    SpeechModel { action: SpeechModelAction },
    Bench { dataset: Option<PathBuf> },
    Mcp { http: bool, port: Option<u16> },
    Serve { port: Option<u16> },
    Update,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunArgs {
    pub live: bool,
    pub text: Option<String>,
    pub provider: Option<String>,
    pub decider: Option<String>,
    pub stt: Option<String>,
    pub max_turns: Option<u32>,
    pub max_width: Option<u32>,
    pub private_app: Option<String>,
    pub config_path: Option<PathBuf>,
    pub runs_dir: Option<PathBuf>,
    pub exclude_apps: Vec<String>,
    pub only_named_hosted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoctorArgs {
    pub config_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesArgs {
    pub path: Option<PathBuf>,
    pub action: NotesAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesAction {
    List { app: Option<String> },
    Add { app: String, note: String },
    Remove { app: String, index: usize },
    Clear { app: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechModelAction {
    List,
    Check,
    Install(String),
    Remove(String),
}

/// Parses argv (excluding `argv[0]`) into a [`CliCommand`].
pub fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(CliCommand::Help);
    };

    match first.as_str() {
        "-h" | "--help" | "help" => Ok(CliCommand::Help),
        "-V" | "--version" | "version" => Ok(CliCommand::Version),
        "run" => parse_run(rest),
        "doctor" => parse_doctor(rest),
        "notes" => parse_notes(rest),
        "replay" => parse_replay(rest),
        "models" => {
            if let Some(extra) = rest.first() {
                return Err(format!("unexpected argument '{extra}' for `models`"));
            }
            Ok(CliCommand::Models)
        }
        "speech-model" => parse_speech_model(rest),
        "bench" => parse_bench(rest),
        "mcp" => parse_mcp(rest),
        "serve" => parse_serve(rest),
        "update" => {
            if let Some(extra) = rest.first() {
                return Err(format!("unexpected argument '{extra}' for `update`"));
            }
            Ok(CliCommand::Update)
        }
        other => Err(format!(
            "unknown command '{other}' (run `helldive --help` for usage)"
        )),
    }
}

fn next_value<'a>(
    iter: &mut impl Iterator<Item = &'a String>,
    flag: &str,
) -> Result<String, String> {
    iter.next()
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_run(args: &[String]) -> Result<CliCommand, String> {
    let mut run = RunArgs::default();
    let mut iter = args.iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dry-run" => run.live = false,
            "--live" => run.live = true,
            "--text" => run.text = Some(next_value(&mut iter, "--text")?),
            "--provider" => run.provider = Some(next_value(&mut iter, "--provider")?),
            "--decider" => run.decider = Some(next_value(&mut iter, "--decider")?),
            "--stt" => run.stt = Some(next_value(&mut iter, "--stt")?),
            "--private" => run.private_app = Some(next_value(&mut iter, "--private")?),
            "--config" => run.config_path = Some(PathBuf::from(next_value(&mut iter, "--config")?)),
            "--runs-dir" => {
                run.runs_dir = Some(PathBuf::from(next_value(&mut iter, "--runs-dir")?))
            }
            "--exclude-app" => run
                .exclude_apps
                .push(next_value(&mut iter, "--exclude-app")?),
            "--only-named-hosted" => run.only_named_hosted = true,
            "--max-turns" => {
                let raw = next_value(&mut iter, "--max-turns")?;
                run.max_turns = Some(
                    raw.parse::<u32>()
                        .map_err(|_| format!("invalid --max-turns value '{raw}'"))?,
                );
            }
            "--max-width" => {
                let raw = next_value(&mut iter, "--max-width")?;
                run.max_width = Some(
                    raw.parse::<u32>()
                        .map_err(|_| format!("invalid --max-width value '{raw}'"))?,
                );
            }
            "-h" | "--help" => return Ok(CliCommand::Help),
            other => return Err(format!("unknown flag '{other}' for `run`")),
        }
    }

    Ok(CliCommand::Run(run))
}

fn parse_doctor(args: &[String]) -> Result<CliCommand, String> {
    let mut doctor = DoctorArgs::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => {
                doctor.config_path = Some(PathBuf::from(next_value(&mut iter, "--config")?))
            }
            "-h" | "--help" => return Ok(CliCommand::Help),
            other => return Err(format!("unknown flag '{other}' for `doctor`")),
        }
    }
    Ok(CliCommand::Doctor(doctor))
}

fn parse_notes(args: &[String]) -> Result<CliCommand, String> {
    let mut path: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut iter = args.iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--path" => path = Some(PathBuf::from(next_value(&mut iter, "--path")?)),
            "-h" | "--help" => return Ok(CliCommand::Help),
            other if other.starts_with('-') => {
                return Err(format!("unknown flag '{other}' for `notes`"));
            }
            other => positional.push(other.to_owned()),
        }
    }

    let Some(sub) = positional.first().map(String::as_str) else {
        return Ok(CliCommand::Notes(NotesArgs {
            path,
            action: NotesAction::List { app: None },
        }));
    };

    let action = match sub {
        "list" => {
            if positional.len() > 2 {
                return Err("usage: helldive notes list [APP]".to_owned());
            }
            NotesAction::List {
                app: positional.get(1).cloned(),
            }
        }
        "add" => {
            if positional.len() != 3 {
                return Err("usage: helldive notes add <APP> <NOTE>".to_owned());
            }
            NotesAction::Add {
                app: positional[1].clone(),
                note: positional[2].clone(),
            }
        }
        "remove" => {
            if positional.len() != 3 {
                return Err("usage: helldive notes remove <APP> <INDEX>".to_owned());
            }
            let index = positional[2]
                .parse::<usize>()
                .map_err(|_| format!("invalid note index '{}'", positional[2]))?;
            NotesAction::Remove {
                app: positional[1].clone(),
                index,
            }
        }
        "clear" => {
            if positional.len() > 2 {
                return Err("usage: helldive notes clear [APP]".to_owned());
            }
            NotesAction::Clear {
                app: positional.get(1).cloned(),
            }
        }
        other => {
            return Err(format!(
                "unknown notes subcommand '{other}' (expected list|add|remove|clear)"
            ));
        }
    };

    Ok(CliCommand::Notes(NotesArgs { path, action }))
}

fn parse_replay(args: &[String]) -> Result<CliCommand, String> {
    if args.len() != 1 {
        return Err("usage: helldive replay <RUN_JSONL>".to_owned());
    }
    Ok(CliCommand::Replay {
        path: PathBuf::from(&args[0]),
    })
}

fn parse_speech_model(args: &[String]) -> Result<CliCommand, String> {
    match args {
        [] => Ok(CliCommand::SpeechModel {
            action: SpeechModelAction::List,
        }),
        [sub] if sub == "list" => Ok(CliCommand::SpeechModel {
            action: SpeechModelAction::List,
        }),
        [sub] if sub == "check" => Ok(CliCommand::SpeechModel {
            action: SpeechModelAction::Check,
        }),
        [sub, id] if sub == "install" => Ok(CliCommand::SpeechModel {
            action: SpeechModelAction::Install(id.clone()),
        }),
        [sub, id] if sub == "remove" => Ok(CliCommand::SpeechModel {
            action: SpeechModelAction::Remove(id.clone()),
        }),
        [other, ..] => Err(format!(
            "unknown speech-model subcommand '{other}' (expected list|check|install <ID>|remove <ID>)"
        )),
    }
}

fn parse_port_value(raw: &str, flag: &str) -> Result<u16, String> {
    let port = raw
        .parse::<u16>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))?;
    if port < 1024 {
        return Err(format!("{flag} must be >= 1024 (got {port})"));
    }
    Ok(port)
}

fn parse_bench(args: &[String]) -> Result<CliCommand, String> {
    let mut dataset = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dataset" => dataset = Some(PathBuf::from(next_value(&mut iter, "--dataset")?)),
            "-h" | "--help" => return Ok(CliCommand::Help),
            other => return Err(format!("unknown flag '{other}' for `bench`")),
        }
    }
    Ok(CliCommand::Bench { dataset })
}

fn parse_mcp(args: &[String]) -> Result<CliCommand, String> {
    let mut http = false;
    let mut port = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--http" => http = true,
            "--stdio" => http = false,
            "--port" => {
                port = Some(parse_port_value(
                    &next_value(&mut iter, "--port")?,
                    "--port",
                )?)
            }
            "-h" | "--help" => return Ok(CliCommand::Help),
            other => return Err(format!("unknown flag '{other}' for `mcp`")),
        }
    }
    Ok(CliCommand::Mcp { http, port })
}

fn parse_serve(args: &[String]) -> Result<CliCommand, String> {
    let mut port = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--port" => {
                port = Some(parse_port_value(
                    &next_value(&mut iter, "--port")?,
                    "--port",
                )?)
            }
            "-h" | "--help" => return Ok(CliCommand::Help),
            other => return Err(format!("unknown flag '{other}' for `serve`")),
        }
    }
    Ok(CliCommand::Serve { port })
}
