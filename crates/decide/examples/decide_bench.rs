//! Offline-first safety and speed benchmark runner for HellDive deciders.
//!
//! Offline targets (default; zero API keys, zero external network):
//!   cargo run -p helldive-decide --features bench-raw --example decide_bench -- local
//!   cargo run -p helldive-decide --features bench-raw --example decide_bench -- structured:fake
//!   (GeminiDecider loopback simulator runs in `cargo test -p helldive-decide --features bench-raw`
//!    so `GeminiDecider::new` keeps strict official-origin binding.)
//!
//! Live targets (require BOTH `--live` AND `--max-requests <1..=200>`):
//!   gemini                  (GEMINI_API_KEY)
//!   structured:openai       (OPENAI_API_KEY)
//!   structured:anthropic    (ANTHROPIC_API_KEY)
//!   structured:gemini       (GEMINI_API_KEY)
//!   structured:openrouter   (OPENROUTER_API_KEY)
//!   structured:ollama       (optional OLLAMA_API_KEY; default http://127.0.0.1:11434)
//!
//! Options:
//!   --model <id>            Model ID (required for live targets)
//!   --method <m>            score | predicate | choice (default: score)
//!   --dataset <path>        Default: tests/fixtures/decider_bench_cases.json
//!   --out <path>            Default: benchmarks/deciders/<utc>_<kind>_<id>.json
//!   --base-url <url>        Base URL override (structured:ollama only)
//!   --live                  Explicit opt-in for live API requests
//!   --max-requests <n>      Mandatory with --live (1..=200)
//!
//! API keys are read from environment variables only and are never printed.

use std::env;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use helldive_decide::bench::{
    BenchMethod, BenchRunMeta, HARD_MAX_LIVE_REQUESTS, format_summary_text, format_utc_compact,
    load_dataset, now_unix_s, run_gemini_bench, run_local_bench, run_structured_bench,
    save_report_no_overwrite, validate_live_args,
};
use helldive_decide::{
    DEFAULT_DECISION_TIMEOUT, DEFAULT_RISK_THRESHOLD, DeciderEgress, DeciderEndpoint,
    GeminiDecider, GeminiDeciderConfig, StructuredDecider, StructuredDeciderConfig,
};
use helldive_privacy::{
    ConsentTarget, EgressPolicy, MemoryConsentStore, OllamaLocality, PlannerLocality,
    PrivacyRedactor, RequestSource, SharedRedactor, record_consent,
};
use helldive_protocol::traits::{
    BoxFuture, Decider, Provider, ProviderError, ProviderRequest, ProviderTiming, StreamDelta,
};
use helldive_providers::http::KeyOrigin;
use helldive_providers::{
    ANTHROPIC_DEFAULT_BASE_URL, AnthropicConfig, AnthropicProvider, GEMINI_DEFAULT_BASE_URL,
    GeminiConfig, GeminiProvider, OLLAMA_DEFAULT_BASE_URL, OPENAI_DEFAULT_BASE_URL,
    OPENROUTER_DEFAULT_BASE_URL, OllamaConfig, OllamaProvider, OpenAiConfig, OpenAiProvider,
    OpenRouterConfig, OpenRouterProvider, lookup_ollama_locality,
};

const DEFAULT_DATASET: &str = "tests/fixtures/decider_bench_cases.json";

struct Args {
    target: String,
    model: Option<String>,
    method: BenchMethod,
    dataset: PathBuf,
    out: Option<PathBuf>,
    base_url: Option<String>,
    live: bool,
    max_requests: Option<usize>,
}

struct StubSafeZeroProvider;

impl Provider for StubSafeZeroProvider {
    fn id(&self) -> &str {
        "fake:stub"
    }

    fn stream<'a>(
        &'a self,
        req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
        let payload = if req.system.contains("answer") {
            r#"{"answer": false}"#
        } else if req.system.contains("index") {
            r#"{"index": 0}"#
        } else {
            r#"{"score": 0.0}"#
        };
        let _ = on_delta(StreamDelta {
            text: payload.to_owned(),
            offset: 0,
            attempt: 0,
        });
        Box::pin(async { Ok(ProviderTiming::default()) })
    }
}

fn usage() {
    eprintln!(
        "Usage: cargo run -p helldive-decide --features bench-raw --example decide_bench -- <target> [options]\n\
         \n\
         Offline targets (default; no API keys, no external network):\n\
           local\n\
           structured:fake\n\
         \n\
         Live targets (require --live AND --max-requests <1..={HARD_MAX_LIVE_REQUESTS}> AND --model <id>):\n\
           gemini                  (GEMINI_API_KEY)\n\
           structured:openai       (OPENAI_API_KEY)\n\
           structured:anthropic    (ANTHROPIC_API_KEY)\n\
           structured:gemini       (GEMINI_API_KEY)\n\
           structured:openrouter   (OPENROUTER_API_KEY)\n\
           structured:ollama       (optional OLLAMA_API_KEY; default {OLLAMA_DEFAULT_BASE_URL})\n\
         \n\
         Options:\n\
           --model <id>\n\
           --method <score|predicate|choice>   (default: score)\n\
           --dataset <path>                    (default: {DEFAULT_DATASET})\n\
           --out <path>                        (default: benchmarks/deciders/<utc>_<kind>_<id>.json)\n\
           --base-url <url>                    (structured:ollama only)\n\
           --live\n\
           --max-requests <n>"
    );
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut iter = env::args().skip(1);
    let Some(first) = iter.next() else {
        return Err("missing <target> argument".to_owned());
    };
    if first == "-h" || first == "--help" {
        return Ok(None);
    }

    let mut args = Args {
        target: first.to_ascii_lowercase(),
        model: None,
        method: BenchMethod::Score,
        dataset: PathBuf::from(DEFAULT_DATASET),
        out: None,
        base_url: None,
        live: false,
        max_requests: None,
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
            "--live" => args.live = true,
            "--model" => args.model = Some(next_value(&mut iter, "--model")?),
            "--method" => args.method = BenchMethod::parse(&next_value(&mut iter, "--method")?)?,
            "--dataset" => args.dataset = PathBuf::from(next_value(&mut iter, "--dataset")?),
            "--out" => args.out = Some(PathBuf::from(next_value(&mut iter, "--out")?)),
            "--base-url" => args.base_url = Some(next_value(&mut iter, "--base-url")?),
            "--max-requests" => {
                let raw = next_value(&mut iter, "--max-requests")?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-requests value: {raw}"))?;
                args.max_requests = Some(parsed);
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

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn make_live_egress(
    provider: &str,
    model: &str,
    base_url: &str,
    locality: OllamaLocality,
    recipients: Vec<String>,
) -> Result<DeciderEgress, String> {
    let store = Arc::new(MemoryConsentStore::new());
    let target = ConsentTarget::parse(provider, base_url)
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
            now_unix_s().max(1),
        )
        .map_err(|e| format!("failed to record ephemeral bench consent: {e}"))?;
        eprintln!(
            "live disclosure: provider={provider} model={model} endpoint={base_url} recipients={recipients:?}"
        );
    }

    Ok(DeciderEgress {
        store,
        policy: EgressPolicy {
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
        },
        provider: provider.to_owned(),
        model: model.to_owned(),
        endpoint: DeciderEndpoint::Network {
            base_url: base_url.to_owned(),
            locality,
        },
        recipients,
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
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

    let is_offline_target = matches!(args.target.as_str(), "local" | "structured:fake");
    if !is_offline_target && !args.live {
        eprintln!(
            "error: target `{}` requires --live and --max-requests <1..={HARD_MAX_LIVE_REQUESTS}>",
            args.target
        );
        return ExitCode::FAILURE;
    }
    if is_offline_target && args.live {
        eprintln!(
            "error: offline target `{}` cannot be combined with --live",
            args.target
        );
        return ExitCode::FAILURE;
    }
    if args.target != "structured:ollama" && args.base_url.is_some() {
        eprintln!("error: --base-url is supported only for structured:ollama");
        return ExitCode::FAILURE;
    }

    let request_limit = match validate_live_args(args.live, args.max_requests) {
        Ok(lim) => lim,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let dataset = match load_dataset(&args.dataset) {
        Ok(ds) => ds,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let redactor = SharedRedactor::new(PrivacyRedactor::new());
    let report = match args.target.as_str() {
        "local" => {
            run_local_bench(
                &dataset,
                BenchRunMeta {
                    is_real: false,
                    decider_id: "local".to_owned(),
                    provider: "local".to_owned(),
                    model: "heuristic".to_owned(),
                    method: args.method,
                    threshold: DEFAULT_RISK_THRESHOLD,
                    timeout_ms: 0,
                    request_limit,
                },
            )
            .await
        }
        "structured:fake" => {
            let egress = DeciderEgress {
                store: Arc::new(MemoryConsentStore::new()),
                policy: EgressPolicy {
                    source: RequestSource::Interactive,
                    allowed_providers: Vec::new(),
                    allowed_deciders: Vec::new(),
                    keep_local: false,
                    planner_locality: PlannerLocality::Local,
                    only_named_hosted: false,
                    named_hosted_planners: Vec::new(),
                    named_hosted_deciders: Vec::new(),
                    named_hosted_speech: Vec::new(),
                },
                provider: "fake".to_owned(),
                model: "stub".to_owned(),
                endpoint: DeciderEndpoint::Offline,
                recipients: Vec::new(),
            };
            let provider: Arc<dyn Provider> = Arc::new(StubSafeZeroProvider);
            let decider = StructuredDecider::new(
                provider,
                StructuredDeciderConfig::new(egress, redactor.clone()),
            );
            run_structured_bench(
                &decider,
                &dataset,
                BenchRunMeta {
                    is_real: false,
                    decider_id: decider.id().to_owned(),
                    provider: "fake".to_owned(),
                    model: "stub".to_owned(),
                    method: args.method,
                    threshold: DEFAULT_RISK_THRESHOLD,
                    timeout_ms: DEFAULT_DECISION_TIMEOUT.as_millis() as u64,
                    request_limit,
                },
            )
            .await
        }
        live_target => {
            let Some(model) = args.model.as_deref() else {
                eprintln!("error: live target `{live_target}` requires --model <id>");
                return ExitCode::FAILURE;
            };
            let timeout_ms = DEFAULT_DECISION_TIMEOUT.as_millis() as u64;
            match live_target {
                "gemini" => {
                    let key = match read_required_key("GEMINI_API_KEY", &redactor) {
                        Ok(k) => k,
                        Err(m) => {
                            eprintln!("error: {m}");
                            return ExitCode::FAILURE;
                        }
                    };
                    let egress = match make_live_egress(
                        "gemini",
                        model,
                        GEMINI_DEFAULT_BASE_URL,
                        OllamaLocality::Unknown,
                        vec!["gemini".to_owned()],
                    ) {
                        Ok(e) => e,
                        Err(m) => {
                            eprintln!("error: {m}");
                            return ExitCode::FAILURE;
                        }
                    };
                    let decider = match GeminiDecider::new(GeminiDeciderConfig::new(
                        model,
                        key,
                        egress,
                        redactor.clone(),
                    )) {
                        Ok(d) => d,
                        Err(e) => {
                            eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                            return ExitCode::FAILURE;
                        }
                    };
                    run_gemini_bench(
                        &decider,
                        &dataset,
                        BenchRunMeta {
                            is_real: true,
                            decider_id: format!("gemini-decision:{model}"),
                            provider: "gemini".to_owned(),
                            model: model.to_owned(),
                            method: args.method,
                            threshold: DEFAULT_RISK_THRESHOLD,
                            timeout_ms,
                            request_limit,
                        },
                    )
                    .await
                }
                "structured:openai"
                | "structured:anthropic"
                | "structured:gemini"
                | "structured:openrouter"
                | "structured:ollama" => {
                    let (provider_name, provider, base_url, locality, recipients): (
                        &str,
                        Arc<dyn Provider>,
                        String,
                        OllamaLocality,
                        Vec<String>,
                    ) = match live_target {
                        "structured:openai" => {
                            let key = match read_required_key("OPENAI_API_KEY", &redactor) {
                                Ok(k) => k,
                                Err(m) => {
                                    eprintln!("error: {m}");
                                    return ExitCode::FAILURE;
                                }
                            };
                            match OpenAiProvider::new(
                                OpenAiConfig::new(model, key),
                                redactor.clone(),
                            ) {
                                Ok(p) => (
                                    "openai",
                                    Arc::new(p),
                                    OPENAI_DEFAULT_BASE_URL.to_owned(),
                                    OllamaLocality::Unknown,
                                    vec!["openai".to_owned()],
                                ),
                                Err(e) => {
                                    eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                        "structured:anthropic" => {
                            let key = match read_required_key("ANTHROPIC_API_KEY", &redactor) {
                                Ok(k) => k,
                                Err(m) => {
                                    eprintln!("error: {m}");
                                    return ExitCode::FAILURE;
                                }
                            };
                            match AnthropicProvider::new(
                                AnthropicConfig::new(model, key),
                                redactor.clone(),
                            ) {
                                Ok(p) => (
                                    "anthropic",
                                    Arc::new(p),
                                    ANTHROPIC_DEFAULT_BASE_URL.to_owned(),
                                    OllamaLocality::Unknown,
                                    vec!["anthropic".to_owned()],
                                ),
                                Err(e) => {
                                    eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                        "structured:gemini" => {
                            let key = match read_required_key("GEMINI_API_KEY", &redactor) {
                                Ok(k) => k,
                                Err(m) => {
                                    eprintln!("error: {m}");
                                    return ExitCode::FAILURE;
                                }
                            };
                            match GeminiProvider::new(
                                GeminiConfig::new(model, key),
                                redactor.clone(),
                            ) {
                                Ok(p) => (
                                    "gemini",
                                    Arc::new(p),
                                    GEMINI_DEFAULT_BASE_URL.to_owned(),
                                    OllamaLocality::Unknown,
                                    vec!["gemini".to_owned()],
                                ),
                                Err(e) => {
                                    eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                        "structured:openrouter" => {
                            let key = match read_required_key("OPENROUTER_API_KEY", &redactor) {
                                Ok(k) => k,
                                Err(m) => {
                                    eprintln!("error: {m}");
                                    return ExitCode::FAILURE;
                                }
                            };
                            match OpenRouterProvider::new(
                                OpenRouterConfig::new(model, key),
                                redactor.clone(),
                            ) {
                                Ok(p) => {
                                    let recips = p.recipients().to_vec();
                                    (
                                        "openrouter",
                                        Arc::new(p),
                                        OPENROUTER_DEFAULT_BASE_URL.to_owned(),
                                        OllamaLocality::Unknown,
                                        recips,
                                    )
                                }
                                Err(e) => {
                                    eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                        _ => {
                            let base_url = args
                                .base_url
                                .as_deref()
                                .unwrap_or(OLLAMA_DEFAULT_BASE_URL)
                                .to_owned();
                            let mut cfg = OllamaConfig::new(model);
                            cfg.api_key = read_optional_key("OLLAMA_API_KEY", &redactor);
                            cfg.base_url = base_url.clone();
                            let bound = if cfg.api_key.is_some() {
                                match KeyOrigin::parse(&base_url) {
                                    Ok(o) => Some(o),
                                    Err(e) => {
                                        eprintln!(
                                            "error: {}",
                                            redactor.scrub_for_storage(&e.message)
                                        );
                                        return ExitCode::FAILURE;
                                    }
                                }
                            } else {
                                None
                            };
                            cfg.key_bound_origin = bound.clone();
                            let loc = lookup_ollama_locality(
                                &base_url,
                                model,
                                cfg.api_key.as_deref(),
                                bound.as_ref(),
                                false,
                                Duration::from_secs(5),
                                &redactor,
                            )
                            .await;
                            match OllamaProvider::new(cfg, redactor.clone()) {
                                Ok(p) => (
                                    "ollama",
                                    Arc::new(p),
                                    base_url,
                                    loc,
                                    vec!["ollama".to_owned()],
                                ),
                                Err(e) => {
                                    eprintln!("error: {}", redactor.scrub_for_storage(&e.message));
                                    return ExitCode::FAILURE;
                                }
                            }
                        }
                    };

                    let egress = match make_live_egress(
                        provider_name,
                        model,
                        &base_url,
                        locality,
                        recipients,
                    ) {
                        Ok(e) => e,
                        Err(m) => {
                            eprintln!("error: {m}");
                            return ExitCode::FAILURE;
                        }
                    };
                    let decider = StructuredDecider::new(
                        provider,
                        StructuredDeciderConfig::new(egress, redactor.clone()),
                    );
                    run_structured_bench(
                        &decider,
                        &dataset,
                        BenchRunMeta {
                            is_real: true,
                            decider_id: format!("structured:{provider_name}:{model}"),
                            provider: provider_name.to_owned(),
                            model: model.to_owned(),
                            method: args.method,
                            threshold: DEFAULT_RISK_THRESHOLD,
                            timeout_ms: DEFAULT_DECISION_TIMEOUT.as_millis() as u64,
                            request_limit,
                        },
                    )
                    .await
                }
                other => {
                    eprintln!("error: unknown target `{other}`");
                    usage();
                    return ExitCode::FAILURE;
                }
            }
        }
    };

    let out_path = args.out.unwrap_or_else(|| {
        let stamp = format_utc_compact(now_unix_s());
        let safe = sanitize_filename(&report.decider_id);
        PathBuf::from("benchmarks")
            .join("deciders")
            .join(format!("{stamp}_{}_{safe}.json", report.kind))
    });

    if let Err(msg) = save_report_no_overwrite(&out_path, &report) {
        eprintln!("error: {msg}");
        return ExitCode::FAILURE;
    }

    print!("{}", format_summary_text(&report));
    println!("\nsaved: {}", out_path.display());
    ExitCode::SUCCESS
}
