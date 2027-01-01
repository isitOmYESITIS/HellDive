//! Real provider factory enforcing key redaction, Ollama locality checks,
//! and the unified `helldive_privacy::require_egress` privacy gate.

use std::env;
use std::time::Duration;

use helldive_config::Config;
use helldive_privacy::{
    ConsentStore, EgressEndpoint, EgressPolicy, EgressRequest, EgressRole, FileConsentStore,
    MemoryConsentStore, OllamaLocality, PlannerLocality, RequestSource, SharedRedactor,
    default_consent_path, require_egress,
};
use helldive_protocol::traits::Provider;
use helldive_providers::{
    ANTHROPIC_DEFAULT_BASE_URL, AnthropicConfig, AnthropicProvider, DEEPSEEK_DEFAULT_BASE_URL,
    DeepSeekConfig, DeepSeekProvider, FakeProvider, GEMINI_DEFAULT_BASE_URL, GeminiConfig,
    GeminiProvider, LMSTUDIO_DEFAULT_BASE_URL, LmStudioConfig, LmStudioProvider,
    OLLAMA_DEFAULT_BASE_URL, OPENAI_DEFAULT_BASE_URL, OPENROUTER_DEFAULT_BASE_URL, OllamaConfig,
    OllamaProvider, OpenAiConfig, OpenAiProvider, OpenRouterConfig, OpenRouterProvider,
    VERCEL_DEFAULT_BASE_URL, VLLM_DEFAULT_BASE_URL, VercelConfig, VercelProvider, VllmConfig,
    VllmProvider, is_loopback_host, lookup_ollama_locality,
};

/// Parsed `<vendor>:<model>` specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub vendor: String,
    pub model: String,
}

/// Parses `vendor:model` and rejects bare vendor names (e.g. `"gemini"`).
pub fn parse_provider_spec(raw: &str) -> Result<ProviderSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("provider spec is empty (e.g. fake:demo, ollama:gemma3:4b)".to_owned());
    }
    if trimmed.eq_ignore_ascii_case("demo") {
        return Ok(ProviderSpec {
            vendor: "fake".to_owned(),
            model: "demo".to_owned(),
        });
    }
    let Some((vendor, model)) = trimmed.split_once(':') else {
        return Err(format!(
            "missing model name in provider '{trimmed}' — expected '{trimmed}:<model>'"
        ));
    };
    let vendor_norm = match vendor.trim().to_ascii_lowercase().as_str() {
        "claude" => "anthropic",
        "google" => "gemini",
        other => other,
    }
    .to_owned();
    let model = model.trim().to_owned();
    if vendor_norm.is_empty() || model.is_empty() {
        return Err(format!(
            "invalid provider spec '{trimmed}' — expected '<vendor>:<model>'"
        ));
    }
    Ok(ProviderSpec {
        vendor: vendor_norm,
        model,
    })
}

/// Derives disclosed recipients for `consent.json`.
///
/// For routing gateways (`openrouter`, `vercel`), includes the upstream vendor
/// prefix when present (e.g. `openrouter:anthropic/claude-...` -> `["openrouter", "anthropic"]`).
#[must_use]
pub fn recipients_for(spec: &ProviderSpec) -> Vec<String> {
    match spec.vendor.as_str() {
        "openrouter" | "vercel" => {
            let mut out = vec![spec.vendor.clone()];
            if let Some((upstream, _)) = spec.model.split_once('/') {
                let u = upstream.trim().to_ascii_lowercase();
                if !u.is_empty() && u != spec.vendor {
                    out.push(u);
                }
            }
            out
        }
        other => vec![other.to_owned()],
    }
}

fn read_env_key(cfg: &Config, vendor: &str, defaults: &[&str]) -> Option<(String, String)> {
    if let Some(custom) = cfg.key_envs.get(vendor)
        && let Ok(val) = env::var(custom)
        && !val.trim().is_empty()
    {
        return Some((custom.clone(), val.trim().to_owned()));
    }
    for name in defaults {
        if let Ok(val) = env::var(name)
            && !val.trim().is_empty()
        {
            return Some(((*name).to_owned(), val.trim().to_owned()));
        }
    }
    None
}

fn require_env_key(cfg: &Config, vendor: &str, defaults: &[&str]) -> Result<String, String> {
    read_env_key(cfg, vendor, defaults)
        .map(|(_, val)| val)
        .ok_or_else(|| {
            let hint = defaults.first().copied().unwrap_or("API_KEY");
            format!(
                "missing API key for '{vendor}'. Set {hint} (e.g. PowerShell: `$env:{hint} = \"...\"`) or store it in HellDive.exe."
            )
        })
}

fn base_url_for(cfg: &Config, vendor: &str, default_url: &str) -> String {
    cfg.base_urls
        .get(vendor)
        .cloned()
        .unwrap_or_else(|| default_url.to_owned())
}

fn host_is_loopback(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = if let Some(after) = authority.strip_prefix('[') {
        after.find(']').map_or(authority, |end| &after[..end])
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    is_loopback_host(host)
}

fn make_policy(
    cfg: &Config,
    only_named_hosted: bool,
    named_provider: Option<&str>,
) -> EgressPolicy {
    let named_planners = if let Some(p) = named_provider {
        vec![p.to_owned()]
    } else {
        Vec::new()
    };
    EgressPolicy {
        source: RequestSource::Cli,
        allowed_providers: cfg.allowed_providers.clone(),
        allowed_deciders: cfg.allowed_deciders.clone(),
        keep_local: true,
        planner_locality: PlannerLocality::Unknown,
        only_named_hosted,
        named_hosted_planners: named_planners,
        named_hosted_deciders: Vec::new(),
        named_hosted_speech: Vec::new(),
    }
}

/// Builds a checked [`Provider`] after running `lookup_ollama_locality` (for
/// Ollama) and `helldive_privacy::require_egress` (for every backend).
pub async fn build_provider_checked(
    cfg: &Config,
    redactor: SharedRedactor,
    only_named_hosted: bool,
    named_on_cli: bool,
) -> Result<(Box<dyn Provider>, &'static str), String> {
    let spec = parse_provider_spec(&cfg.provider)?;
    let consent_store: Box<dyn ConsentStore> = match default_consent_path() {
        Some(path) => Box::new(FileConsentStore::new(path)),
        None => Box::new(MemoryConsentStore::new()),
    };
    let named_arg = named_on_cli.then_some(cfg.provider.as_str());
    let policy = make_policy(cfg, only_named_hosted, named_arg);

    match spec.vendor.as_str() {
        "fake" => {
            require_egress(
                consent_store.as_ref(),
                &policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "fake",
                    model: &spec.model,
                    endpoint: EgressEndpoint::Offline,
                    recipients: &[],
                },
            )
            .map_err(|reason| format!("blocked by egress policy: {reason:?}"))?;

            let provider: Box<dyn Provider> = match spec.model.as_str() {
                "demo" => Box::new(FakeProvider::demo()),
                "fixture" => Box::new(FakeProvider::fixture()),
                other => {
                    return Err(format!(
                        "unknown fake provider script '{other}' (expected fake:demo|fake:fixture)"
                    ));
                }
            };
            Ok((provider, "offline"))
        }
        "ollama" => {
            let base_url = base_url_for(cfg, "ollama", OLLAMA_DEFAULT_BASE_URL);
            let api_key = read_env_key(cfg, "ollama", &["OLLAMA_API_KEY"]).map(|(_, v)| v);
            let locality = lookup_ollama_locality(
                &base_url,
                &spec.model,
                api_key.as_deref(),
                None,
                cfg.allow_cleartext_base_url,
                Duration::from_secs(5),
                &redactor,
            )
            .await;
            let recips_owned = recipients_for(&spec);
            let recips_ref: Vec<&str> = recips_owned.iter().map(String::as_str).collect();
            let label = if matches!(locality, OllamaLocality::Local) {
                "local"
            } else {
                "consented"
            };
            require_egress(
                consent_store.as_ref(),
                &policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "ollama",
                    model: &spec.model,
                    endpoint: EgressEndpoint::Network {
                        base_url: &base_url,
                        locality: &locality,
                    },
                    recipients: &recips_ref,
                },
            )
            .map_err(|reason| {
                format!(
                    "blocked by egress/consent policy ({reason:?}). Ensure Ollama is running locally at {base_url} and '{model}' is pulled, or accept disclosure in HellDive.exe.",
                    model = spec.model
                )
            })?;

            let mut ocfg = OllamaConfig::new(&spec.model);
            ocfg.base_url = base_url;
            ocfg.api_key = api_key;
            ocfg.allow_cleartext_remote = cfg.allow_cleartext_base_url;
            let provider = OllamaProvider::new(ocfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), label))
        }
        "lmstudio" => {
            let base_url = base_url_for(cfg, "lmstudio", LMSTUDIO_DEFAULT_BASE_URL);
            let api_key = read_env_key(cfg, "lmstudio", &["LMSTUDIO_API_KEY"]).map(|(_, v)| v);
            let locality = if host_is_loopback(&base_url) {
                OllamaLocality::Local
            } else {
                OllamaLocality::Remote(base_url.clone())
            };
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let mut lcfg = LmStudioConfig::new(&spec.model);
            lcfg.base_url = base_url;
            lcfg.api_key = api_key;
            lcfg.allow_cleartext_remote = cfg.allow_cleartext_base_url;
            let provider = LmStudioProvider::new(lcfg, redactor).map_err(|e| e.to_string())?;
            let label = if matches!(locality, OllamaLocality::Local) {
                "local"
            } else {
                "consented"
            };
            Ok((Box::new(provider), label))
        }
        "vllm" => {
            let base_url = base_url_for(cfg, "vllm", VLLM_DEFAULT_BASE_URL);
            let api_key = read_env_key(cfg, "vllm", &["VLLM_API_KEY"]).map(|(_, v)| v);
            let locality = if host_is_loopback(&base_url) {
                OllamaLocality::Local
            } else {
                OllamaLocality::Remote(base_url.clone())
            };
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let mut vcfg = VllmConfig::new(&spec.model);
            vcfg.base_url = base_url;
            vcfg.api_key = api_key;
            vcfg.allow_cleartext_remote = cfg.allow_cleartext_base_url;
            let provider = VllmProvider::new(vcfg, redactor).map_err(|e| e.to_string())?;
            let label = if matches!(locality, OllamaLocality::Local) {
                "local"
            } else {
                "consented"
            };
            Ok((Box::new(provider), label))
        }
        "openai" => {
            let base_url = base_url_for(cfg, "openai", OPENAI_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "openai", &["OPENAI_API_KEY"])?;
            let mut pcfg = OpenAiConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = OpenAiProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        "anthropic" => {
            let base_url = base_url_for(cfg, "anthropic", ANTHROPIC_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "anthropic", &["ANTHROPIC_API_KEY"])?;
            let mut pcfg = AnthropicConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = AnthropicProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        "gemini" => {
            let base_url = base_url_for(cfg, "gemini", GEMINI_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"])?;
            let mut pcfg = GeminiConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = GeminiProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        "openrouter" => {
            let base_url = base_url_for(cfg, "openrouter", OPENROUTER_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "openrouter", &["OPENROUTER_API_KEY"])?;
            let mut pcfg = OpenRouterConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = OpenRouterProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        "deepseek" => {
            let base_url = base_url_for(cfg, "deepseek", DEEPSEEK_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "deepseek", &["DEEPSEEK_API_KEY"])?;
            let mut pcfg = DeepSeekConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = DeepSeekProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        "vercel" => {
            let base_url = base_url_for(cfg, "vercel", VERCEL_DEFAULT_BASE_URL);
            let locality = OllamaLocality::Remote(base_url.clone());
            require_hosted_or_local(consent_store.as_ref(), &policy, &spec, &base_url, &locality)?;
            let key = require_env_key(cfg, "vercel", &["AI_GATEWAY_API_KEY"])?;
            let mut pcfg = VercelConfig::new(&spec.model, key);
            pcfg.base_url = base_url;
            let provider = VercelProvider::new(pcfg, redactor).map_err(|e| e.to_string())?;
            Ok((Box::new(provider), "consented"))
        }
        other => Err(format!(
            "unsupported provider '{other}' (run `helldive models` to list supported prefixes)"
        )),
    }
}

fn require_hosted_or_local(
    consent_store: &dyn ConsentStore,
    policy: &EgressPolicy,
    spec: &ProviderSpec,
    base_url: &str,
    locality: &OllamaLocality,
) -> Result<(), String> {
    let recips_owned = recipients_for(spec);
    let recips_ref: Vec<&str> = recips_owned.iter().map(String::as_str).collect();
    require_egress(
        consent_store,
        policy,
        &EgressRequest {
            role: EgressRole::Planner,
            provider: &spec.vendor,
            model: &spec.model,
            endpoint: EgressEndpoint::Network {
                base_url,
                locality,
            },
            recipients: &recips_ref,
        },
    )
    .map_err(|reason| {
        format!(
            "blocked by egress/consent policy ({reason:?}) for '{}:{}'. Accept disclosure in HellDive.exe first so consent.json authorizes this recipient.",
            spec.vendor, spec.model
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_privacy::PrivacyRedactor;

    #[test]
    fn parses_specs_aliases_and_rejects_bare_vendors() {
        assert_eq!(
            parse_provider_spec("ollama:gemma3:4b").unwrap(),
            ProviderSpec {
                vendor: "ollama".to_owned(),
                model: "gemma3:4b".to_owned()
            }
        );
        assert_eq!(
            parse_provider_spec("claude:haiku").unwrap().vendor,
            "anthropic"
        );
        assert_eq!(
            parse_provider_spec("google:flash").unwrap().vendor,
            "gemini"
        );
        assert_eq!(parse_provider_spec("demo").unwrap().model, "demo");
        assert!(parse_provider_spec("gemini").is_err());
        assert!(parse_provider_spec("openai:").is_err());
        assert!(parse_provider_spec("").is_err());
    }

    #[test]
    fn recipients_include_upstream_routing_vendors() {
        let or_spec = parse_provider_spec("openrouter:anthropic/claude-sonnet-4").unwrap();
        assert_eq!(recipients_for(&or_spec), vec!["openrouter", "anthropic"]);

        let oa_spec = parse_provider_spec("openai:gpt-5").unwrap();
        assert_eq!(recipients_for(&oa_spec), vec!["openai"]);
    }

    #[tokio::test]
    async fn hosted_provider_is_blocked_without_consent_before_reading_keys() {
        let cfg = Config {
            provider: "openai:gpt-5".to_owned(),
            ..Config::default()
        };
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let err = build_provider_checked(&cfg, redactor, true, false)
            .await
            .err()
            .expect("hosted provider without consent or named flag must fail closed");
        assert!(err.contains("egress") || err.contains("consent"));
    }
}
