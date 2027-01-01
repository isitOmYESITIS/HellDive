//! Manual live smoke-test runner for HellDive provider adapters.
//!
//! Usage:
//!   cargo run -p helldive-providers --example smoke -- <provider> <model> [options]
//!
//! Providers & key env vars (keys are never accepted on the CLI and never printed):
//!   fake        (no key; models: demo | fixture)
//!   openai      OPENAI_API_KEY
//!   anthropic   ANTHROPIC_API_KEY
//!   gemini      GEMINI_API_KEY
//!   openrouter  OPENROUTER_API_KEY
//!   ollama      optional OLLAMA_API_KEY (defaults to http://127.0.0.1:11434)
//!
//! Options:
//!   --base-url <url>          Override provider API base URL
//!   --prompt <text>           Override default harmless text prompt
//!   --max-tokens <n>          Maximum output tokens (default: 64)
//!   --api-version <ver>       Anthropic `anthropic-version` header override
//!   --thinking-budget <n>     Gemini `thinkingConfig.thinkingBudget`
//!   --think <true|false>      Ollama `think` toggle
//!
//! Examples are not executed during `cargo test`.

use std::env;
use std::io::{self, Write as _};
use std::ops::ControlFlow;
use std::process::ExitCode;

use helldive_privacy::{PrivacyRedactor, SharedRedactor};
use helldive_protocol::traits::{Provider, ProviderRequest, StreamDelta};
use helldive_providers::{
    AnthropicConfig, AnthropicProvider, FakeProvider, GeminiConfig, GeminiProvider, KeyOrigin,
    OllamaConfig, OllamaProvider, OpenAiConfig, OpenAiProvider, OpenRouterConfig,
    OpenRouterProvider,
};

const DEFAULT_PROMPT: &str = "Reply with the single word: ok";

struct Args {
    provider: String,
    model: String,
    base_url: Option<String>,
    prompt: String,
    max_tokens: u32,
    api_version: Option<String>,
    thinking_budget: Option<u32>,
    think: Option<bool>,
}

fn usage() {
    eprintln!(
        "Usage: cargo run -p helldive-providers --example smoke -- <provider> <model> [options]\n\
         \n\
         Providers:\n\
           fake        (no key; models: demo | fixture)\n\
           openai      (reads OPENAI_API_KEY)\n\
           anthropic   (reads ANTHROPIC_API_KEY)\n\
           gemini      (reads GEMINI_API_KEY)\n\
           openrouter  (reads OPENROUTER_API_KEY)\n\
           ollama      (optional OLLAMA_API_KEY; default http://127.0.0.1:11434)\n\
         \n\
         Options:\n\
           --base-url <url>\n\
           --prompt <text>\n\
           --max-tokens <n>       (default: 64)\n\
           --api-version <ver>    (Anthropic only)\n\
           --thinking-budget <n>  (Gemini only)\n\
           --think <true|false>   (Ollama only)\n\
         \n\
         API keys are read only from environment variables and are never printed."
    );
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut iter = env::args().skip(1);
    let Some(first) = iter.next() else {
        return Err("missing <provider> and <model> arguments".to_owned());
    };
    if first == "-h" || first == "--help" {
        return Ok(None);
    }
    let Some(second) = iter.next() else {
        return Err("missing <model> argument".to_owned());
    };
    if second == "-h" || second == "--help" {
        return Ok(None);
    }

    let mut args = Args {
        provider: first.to_ascii_lowercase(),
        model: second,
        base_url: None,
        prompt: DEFAULT_PROMPT.to_owned(),
        max_tokens: 64,
        api_version: None,
        thinking_budget: None,
        think: None,
    };

    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "-h" | "--help" => return Ok(None),
            "--api-key" | "--key" => {
                return Err(
                    "do not pass API keys on the command line; set the provider env var instead"
                        .to_owned(),
                );
            }
            other if other.starts_with("--api-key=") || other.starts_with("--key=") => {
                return Err(
                    "do not pass API keys on the command line; set the provider env var instead"
                        .to_owned(),
                );
            }
            "--base-url" => {
                args.base_url = Some(next_value(&mut iter, "--base-url")?);
            }
            "--prompt" => {
                args.prompt = next_value(&mut iter, "--prompt")?;
            }
            "--max-tokens" => {
                let raw = next_value(&mut iter, "--max-tokens")?;
                args.max_tokens = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --max-tokens value: {raw}"))?;
            }
            "--api-version" => {
                args.api_version = Some(next_value(&mut iter, "--api-version")?);
            }
            "--thinking-budget" => {
                let raw = next_value(&mut iter, "--thinking-budget")?;
                args.thinking_budget = Some(
                    raw.parse::<u32>()
                        .map_err(|_| format!("invalid --thinking-budget value: {raw}"))?,
                );
            }
            "--think" => {
                let raw = next_value(&mut iter, "--think")?;
                args.think = Some(match raw.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => {
                        return Err(format!(
                            "invalid --think value (expected true|false): {raw}"
                        ));
                    }
                });
            }
            other => return Err(format!("unknown option: {other}")),
        }
    }

    Ok(Some(args))
}

fn next_value(iter: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn read_required_key(var_name: &str, redactor: &SharedRedactor) -> Result<String, String> {
    let val = env::var(var_name)
        .map_err(|_| format!("environment variable {var_name} is not set or not valid UTF-8"))?;
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Err(format!("environment variable {var_name} is empty"));
    }
    redactor.remember_secret(trimmed);
    Ok(trimmed.to_owned())
}

fn read_optional_key(var_name: &str, redactor: &SharedRedactor) -> Option<String> {
    let val = env::var(var_name).ok()?;
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    redactor.remember_secret(trimmed);
    Some(trimmed.to_owned())
}

enum SelectedProvider {
    Generic(Box<dyn Provider>),
    OpenRouter(OpenRouterProvider),
}

impl SelectedProvider {
    fn as_provider(&self) -> &dyn Provider {
        match self {
            Self::Generic(p) => p.as_ref(),
            Self::OpenRouter(p) => p,
        }
    }
}

fn build_provider(args: &Args, redactor: &SharedRedactor) -> Result<SelectedProvider, String> {
    match args.provider.as_str() {
        "fake" => {
            let p = match args.model.as_str() {
                "demo" => FakeProvider::demo(),
                "fixture" => FakeProvider::fixture(),
                other => {
                    return Err(format!(
                        "unknown fake model `{other}` (expected `demo` or `fixture`)"
                    ));
                }
            };
            Ok(SelectedProvider::Generic(Box::new(p)))
        }
        "openai" => {
            let key = read_required_key("OPENAI_API_KEY", redactor)?;
            let mut cfg = OpenAiConfig::new(&args.model, key);
            if let Some(ref url) = args.base_url {
                cfg.base_url = url.clone();
            }
            let p = OpenAiProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?;
            Ok(SelectedProvider::Generic(Box::new(p)))
        }
        "anthropic" => {
            let key = read_required_key("ANTHROPIC_API_KEY", redactor)?;
            let mut cfg = AnthropicConfig::new(&args.model, key);
            if let Some(ref url) = args.base_url {
                cfg.base_url = url.clone();
            }
            if let Some(ref ver) = args.api_version {
                cfg.api_version = ver.clone();
            }
            let p = AnthropicProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?;
            Ok(SelectedProvider::Generic(Box::new(p)))
        }
        "gemini" => {
            let key = read_required_key("GEMINI_API_KEY", redactor)?;
            let mut cfg = GeminiConfig::new(&args.model, key);
            if let Some(ref url) = args.base_url {
                cfg.base_url = url.clone();
            }
            cfg.thinking_budget = args.thinking_budget;
            let p = GeminiProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?;
            Ok(SelectedProvider::Generic(Box::new(p)))
        }
        "openrouter" => {
            let key = read_required_key("OPENROUTER_API_KEY", redactor)?;
            let mut cfg = OpenRouterConfig::new(&args.model, key);
            if let Some(ref url) = args.base_url {
                cfg.base_url = url.clone();
            }
            let p = OpenRouterProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?;
            Ok(SelectedProvider::OpenRouter(p))
        }
        "ollama" => {
            let mut cfg = OllamaConfig::new(&args.model);
            cfg.api_key = read_optional_key("OLLAMA_API_KEY", redactor);
            if let Some(ref url) = args.base_url {
                cfg.base_url = url.clone();
            }
            cfg.key_bound_origin = if cfg.api_key.is_some() {
                Some(KeyOrigin::parse(&cfg.base_url).map_err(|e| e.message)?)
            } else {
                None
            };
            cfg.think = args.think;
            let p = OllamaProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?;
            Ok(SelectedProvider::Generic(Box::new(p)))
        }
        other => Err(format!(
            "unknown provider `{other}` (expected: fake, openai, anthropic, gemini, openrouter, ollama)"
        )),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => {
            usage();
            return ExitCode::SUCCESS;
        }
        Err(msg) => {
            eprintln!("error: {msg}");
            usage();
            return ExitCode::FAILURE;
        }
    };

    let redactor = SharedRedactor::new(PrivacyRedactor::new());
    let selected = match build_provider(&args, &redactor) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {}", redactor.scrub_for_storage(&msg));
            return ExitCode::FAILURE;
        }
    };

    let req = ProviderRequest {
        system: "Respond concisely to this harmless connectivity test.".to_owned(),
        prompt: args.prompt,
        frames: Vec::new(),
        max_tokens: args.max_tokens,
        temperature: Some(0.0),
    };

    let mut reply = String::new();
    let provider = selected.as_provider();
    let result = provider
        .stream(&req, &mut |delta: StreamDelta| {
            reply.push_str(&delta.text);
            ControlFlow::Continue(())
        })
        .await;

    match result {
        Ok(timing) => {
            let safe_reply = redactor.scrub_for_storage(&reply);
            println!("provider: {}", provider.id());
            println!("reply: {safe_reply}");
            println!(
                "timing: ttft_ms={:?} total_ms={:.2} input_tokens={:?} output_tokens={:?}",
                timing.ttft_ms.map(|v| format!("{v:.2}")),
                timing.total_ms,
                timing.input_tokens,
                timing.output_tokens,
            );
            if let SelectedProvider::OpenRouter(ref or) = selected {
                println!("recipients: {:?}", or.recipients());
            }
            let _ = io::stdout().flush();
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!(
                "error ({:?}): {}",
                err.kind,
                redactor.scrub_for_storage(&err.message)
            );
            ExitCode::FAILURE
        }
    }
}
