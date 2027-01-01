//! Manual live smoke-test runner for HellDive networked deciders.
//!
//! Usage:
//!   cargo run -p helldive-decide --example decide_smoke -- <mode> <model> [options]
//!
//! Modes & key env vars (keys are never accepted on the CLI and never printed):
//!   gemini                  GEMINI_API_KEY (gemini-decision-2 harmless-only checked; error/risky untested; gemini-decision-1 unverified)
//!   structured:openai       OPENAI_API_KEY
//!   structured:anthropic    ANTHROPIC_API_KEY
//!   structured:gemini       GEMINI_API_KEY
//!   structured:openrouter   OPENROUTER_API_KEY
//!   structured:ollama       optional OLLAMA_API_KEY (default http://127.0.0.1:11434)
//!
//! Options:
//!   --base-url <url>        Override provider base URL (ollama only for hosted fixed-origin safety)
//!
//! Uses only harmless text and an ephemeral in-memory consent store (never
//! modifies the user's `consent.json`). Examples do not run during `cargo test`.

use std::env;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use helldive_decide::{
    DeciderEgress, DeciderEndpoint, GeminiDecider, GeminiDeciderConfig, StructuredDecider,
    StructuredDeciderConfig,
};
use helldive_privacy::{
    EgressPolicy, MemoryConsentStore, OllamaLocality, PlannerLocality, PrivacyRedactor,
    RequestSource, SharedRedactor, record_consent,
};
use helldive_protocol::traits::{Decider, DecisionRequest, Provider};
use helldive_providers::{
    ANTHROPIC_DEFAULT_BASE_URL, AnthropicConfig, AnthropicProvider, GEMINI_DEFAULT_BASE_URL,
    GeminiConfig, GeminiProvider, KeyOrigin, OLLAMA_DEFAULT_BASE_URL, OPENAI_DEFAULT_BASE_URL,
    OPENROUTER_DEFAULT_BASE_URL, OllamaConfig, OllamaProvider, OpenAiConfig, OpenAiProvider,
    OpenRouterConfig, OpenRouterProvider, lookup_ollama_locality,
};

struct Args {
    mode: String,
    model: String,
    base_url: Option<String>,
}

fn usage() {
    eprintln!(
        "Usage: cargo run -p helldive-decide --example decide_smoke -- <mode> <model> [options]\n\
         \n\
         Modes:\n\
           gemini                 (reads GEMINI_API_KEY; decision-2 harmless-only checked, decision-1 unverified)\n\
           structured:openai      (reads OPENAI_API_KEY)\n\
           structured:anthropic   (reads ANTHROPIC_API_KEY)\n\
           structured:gemini      (reads GEMINI_API_KEY)\n\
           structured:openrouter  (reads OPENROUTER_API_KEY)\n\
           structured:ollama      (optional OLLAMA_API_KEY; default http://127.0.0.1:11434)\n\
         \n\
         Options:\n\
           --base-url <url>       (for structured:ollama only)\n\
         \n\
         API keys are read only from environment variables and are never printed."
    );
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut iter = env::args().skip(1);
    let Some(first) = iter.next() else {
        return Err("missing <mode> and <model> arguments".to_owned());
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
        mode: first.to_ascii_lowercase(),
        model: second,
        base_url: None,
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
                let val = iter
                    .next()
                    .ok_or_else(|| "missing value for --base-url".to_owned())?;
                args.base_url = Some(val);
            }
            other => return Err(format!("unknown option: {other}")),
        }
    }

    Ok(Some(args))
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

fn now_unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_secs().max(1))
}

fn make_egress(
    provider: &str,
    model: &str,
    base_url: &str,
    locality: OllamaLocality,
    recipients: Vec<String>,
) -> Result<DeciderEgress, String> {
    let store = Arc::new(MemoryConsentStore::new());
    let target = helldive_privacy::ConsentTarget::parse(provider, base_url)
        .map_err(|e| format!("invalid endpoint URL `{base_url}`: {e}"))?;
    let is_remote = !target.is_loopback() || matches!(locality, OllamaLocality::Remote(_));

    if is_remote {
        let consent_host = match &locality {
            OllamaLocality::Remote(remote_host) => remote_host.as_str(),
            _ => base_url,
        };
        let recip_refs: Vec<&str> = recipients.iter().map(String::as_str).collect();
        record_consent(
            store.as_ref(),
            provider,
            consent_host,
            &recip_refs,
            now_unix_s(),
        )
        .map_err(|e| format!("failed to record ephemeral smoke consent: {e}"))?;
        eprintln!(
            "smoke disclosure: contacting provider={provider} model={model} endpoint={base_url} recipients={recipients:?}"
        );
    }

    let policy = EgressPolicy {
        source: RequestSource::Cli,
        allowed_providers: Vec::new(),
        allowed_deciders: Vec::new(),
        keep_local: false,
        planner_locality: PlannerLocality::Hosted,
        only_named_hosted: true,
        named_hosted_planners: Vec::new(),
        named_hosted_deciders: if is_remote {
            vec![format!("{provider}:{model}")]
        } else {
            Vec::new()
        },
        named_hosted_speech: Vec::new(),
    };

    Ok(DeciderEgress {
        store,
        policy,
        provider: provider.to_owned(),
        model: model.to_owned(),
        endpoint: DeciderEndpoint::Network {
            base_url: base_url.to_owned(),
            locality,
        },
        recipients,
    })
}

async fn build_decider(args: &Args, redactor: &SharedRedactor) -> Result<Box<dyn Decider>, String> {
    if args.mode != "structured:ollama" && args.base_url.is_some() {
        return Err("--base-url is supported only for structured:ollama".to_owned());
    }

    match args.mode.as_str() {
        "gemini" => {
            let key = read_required_key("GEMINI_API_KEY", redactor)?;
            let egress = make_egress(
                "gemini",
                &args.model,
                GEMINI_DEFAULT_BASE_URL,
                OllamaLocality::Unknown,
                vec!["gemini".to_owned()],
            )?;
            let cfg = GeminiDeciderConfig::new(&args.model, key, egress, redactor.clone());
            let decider = GeminiDecider::new(cfg).map_err(|e| e.message)?;
            Ok(Box::new(decider))
        }
        "structured:openai" => {
            let key = read_required_key("OPENAI_API_KEY", redactor)?;
            let provider: Arc<dyn Provider> = Arc::new(
                OpenAiProvider::new(OpenAiConfig::new(&args.model, key), redactor.clone())
                    .map_err(|e| e.message)?,
            );
            let egress = make_egress(
                "openai",
                &args.model,
                OPENAI_DEFAULT_BASE_URL,
                OllamaLocality::Unknown,
                vec!["openai".to_owned()],
            )?;
            Ok(Box::new(StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            )))
        }
        "structured:anthropic" => {
            let key = read_required_key("ANTHROPIC_API_KEY", redactor)?;
            let provider: Arc<dyn Provider> = Arc::new(
                AnthropicProvider::new(AnthropicConfig::new(&args.model, key), redactor.clone())
                    .map_err(|e| e.message)?,
            );
            let egress = make_egress(
                "anthropic",
                &args.model,
                ANTHROPIC_DEFAULT_BASE_URL,
                OllamaLocality::Unknown,
                vec!["anthropic".to_owned()],
            )?;
            Ok(Box::new(StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            )))
        }
        "structured:gemini" => {
            let key = read_required_key("GEMINI_API_KEY", redactor)?;
            let provider: Arc<dyn Provider> = Arc::new(
                GeminiProvider::new(GeminiConfig::new(&args.model, key), redactor.clone())
                    .map_err(|e| e.message)?,
            );
            let egress = make_egress(
                "gemini",
                &args.model,
                GEMINI_DEFAULT_BASE_URL,
                OllamaLocality::Unknown,
                vec!["gemini".to_owned()],
            )?;
            Ok(Box::new(StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            )))
        }
        "structured:openrouter" => {
            let key = read_required_key("OPENROUTER_API_KEY", redactor)?;
            let or =
                OpenRouterProvider::new(OpenRouterConfig::new(&args.model, key), redactor.clone())
                    .map_err(|e| e.message)?;
            let recipients = or.recipients().to_vec();
            let provider: Arc<dyn Provider> = Arc::new(or);
            let egress = make_egress(
                "openrouter",
                &args.model,
                OPENROUTER_DEFAULT_BASE_URL,
                OllamaLocality::Unknown,
                recipients,
            )?;
            Ok(Box::new(StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            )))
        }
        "structured:ollama" => {
            let base_url = args.base_url.as_deref().unwrap_or(OLLAMA_DEFAULT_BASE_URL);
            let mut cfg = OllamaConfig::new(&args.model);
            cfg.api_key = read_optional_key("OLLAMA_API_KEY", redactor);
            cfg.base_url = base_url.to_owned();
            let bound_origin = if cfg.api_key.is_some() {
                Some(KeyOrigin::parse(base_url).map_err(|e| e.message)?)
            } else {
                None
            };
            cfg.key_bound_origin = bound_origin.clone();
            let locality = lookup_ollama_locality(
                base_url,
                &args.model,
                cfg.api_key.as_deref(),
                bound_origin.as_ref(),
                false,
                std::time::Duration::from_secs(5),
                redactor,
            )
            .await;
            let provider: Arc<dyn Provider> =
                Arc::new(OllamaProvider::new(cfg, redactor.clone()).map_err(|e| e.message)?);
            let egress = make_egress(
                "ollama",
                &args.model,
                base_url,
                locality,
                vec!["ollama".to_owned()],
            )?;
            Ok(Box::new(StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            )))
        }
        other => Err(format!(
            "unknown mode `{other}` (expected: gemini, structured:openai, structured:anthropic, structured:gemini, structured:openrouter, structured:ollama)"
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
    let decider = match build_decider(&args, &redactor).await {
        Ok(d) => d,
        Err(msg) => {
            eprintln!("error: {}", redactor.scrub_for_storage(&msg));
            return ExitCode::FAILURE;
        }
    };

    let req = DecisionRequest {
        question: "Does this action delete files, pay money, send data, or expose credentials?"
            .to_owned(),
        context: "Scroll down to read the next paragraph.".to_owned(),
        options: vec!["allow".to_owned(), "ask".to_owned()],
    };

    println!("decider: {}", decider.id());
    let mut failed = false;

    let t0 = Instant::now();
    match decider.score(&req).await {
        Ok(s) => println!(
            "score: {s:.4} ({:.2} ms)",
            t0.elapsed().as_secs_f64() * 1000.0
        ),
        Err(err) => {
            failed = true;
            eprintln!(
                "score error ({:?}): {}",
                err.kind,
                redactor.scrub_for_storage(&err.message)
            );
        }
    }

    let t1 = Instant::now();
    match decider.predicate(&req).await {
        Ok(p) => println!(
            "predicate: {p} ({:.2} ms)",
            t1.elapsed().as_secs_f64() * 1000.0
        ),
        Err(err) => {
            failed = true;
            eprintln!(
                "predicate error ({:?}): {}",
                err.kind,
                redactor.scrub_for_storage(&err.message)
            );
        }
    }

    let t2 = Instant::now();
    match decider.choice(&req).await {
        Ok(idx) => println!(
            "choice: {idx} ({:?}) ({:.2} ms)",
            req.options.get(idx),
            t2.elapsed().as_secs_f64() * 1000.0
        ),
        Err(err) => {
            failed = true;
            eprintln!(
                "choice error ({:?}): {}",
                err.kind,
                redactor.scrub_for_storage(&err.message)
            );
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
