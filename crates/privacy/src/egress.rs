//! Unified egress policy gate combining allowlists, `keep_local`,
//! `--only-named-hosted`, and `consent.json`.
//!
//! Every outgoing request — planner, decider, and speech (STT/TTS) — should
//! pass through [`check_egress`] or [`require_egress`]. Passing one check
//! **never** skips another:
//! - [`RequestSource::Mcp`] and [`RequestSource::LiveStart`] enforce
//!   `allowed_providers` (for `Planner` and `Speech`) and `allowed_deciders`
//!   (for `Decider`) on hosted requests. Empty allowlists block hosted
//!   requests; literal `"*"` opts out of the allowlist. Local requests are
//!   always allowed by the allowlist.
//! - **No** [`RequestSource`] (`Interactive`, `Cli`, `Mcp`, or `LiveStart`) can
//!   skip `keep_local`, `only_named_hosted`, locality validation, or
//!   `consent.json` verification.
//! - Allowlist matching checks exact normalized `provider` or exact normalized
//!   `provider:model` (plus literal `"*"`). Upstream routing recipients remain
//!   governed by `consent.json` (`recipients`).
//! - `named_hosted_*` lists never accept `"*"` and are scoped by
//!   [`EgressRole`], so `--provider openai` never silently authorizes an
//!   inherited env key for decider or speech.
//! - Ollama cloud models (`:cloud` / `-cloud`, after stripping trailing
//!   `:latest`), `OllamaLocality::Remote(_)`, and `OllamaLocality::Unknown`
//!   are **never** treated as local.
//!
//! # Known Limits
//! - **Local proxy limit:** A local proxy listening on loopback (`127.0.0.1`,
//!   `localhost`, `::1`) can forward data elsewhere undetected.
//! - **Dynamic router upstream limit:** Gateways such as OpenRouter or Vercel
//!   AI Gateway pick upstreams at response time, which cannot be checked before
//!   sending.
//! - **Ollama alias limit:** Loopback Ollama requires callers to run
//!   `helldive_providers::lookup_ollama_locality` first rather than passing
//!   `OllamaLocality::Local` unchecked.
//! - **Environment key hygiene:** This module gates outgoing requests; callers
//!   constructing providers under `--only-named-hosted` must also avoid
//!   silently loading unrequested env keys from the process environment.

use std::fmt;

use crate::consent::{
    ConsentDecision, ConsentDenyReason, ConsentError, ConsentStore, ConsentTarget, OllamaLocality,
    is_ollama_cloud_model_name, require_consent,
};
use crate::credman::normalize_provider_id;

/// Service role for an outgoing request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EgressRole {
    Planner,
    Decider,
    Speech,
}

/// Origin of the request. Intentionally implements **no `Default`**, forcing
/// callers to state explicitly whether allowlists apply (`Mcp` / `LiveStart`).
/// No variant can skip `keep_local`, `only_named_hosted`, or `consent.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestSource {
    Interactive,
    Cli,
    Mcp,
    LiveStart,
}

impl RequestSource {
    #[must_use]
    pub fn enforces_allowlist(self) -> bool {
        matches!(self, Self::Mcp | Self::LiveStart)
    }
}

/// Locality of the active planner, used by `keep_local` when checking
/// `Decider` and `Speech` requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannerLocality {
    Local,
    Hosted,
    Unknown,
}

/// Endpoint descriptor for an outgoing request. Intentionally avoids `Option`
/// so "verified offline" and "unknown" can never be confused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EgressEndpoint<'a> {
    /// Built-in offline / in-process execution with no network URL. Only
    /// allowed for known offline IDs (e.g. `demo`, `fake`, `local` decider,
    /// `off`/`sapi`/`winrt`/on-device speech) and never for `:cloud`/`-cloud`
    /// model names.
    Offline,
    /// HTTP(S) endpoint validated by [`ConsentTarget::parse`] and checked
    /// against `consent.json`.
    Network {
        base_url: &'a str,
        locality: &'a OllamaLocality,
    },
    /// Endpoint URL or locality is missing or could not be determined. Always
    /// fails closed.
    Unknown,
}

/// Egress policy evaluated on every outgoing request. Intentionally implements
/// **no `Default`** so `source` and `planner_locality` are always explicit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressPolicy {
    pub source: RequestSource,
    /// Allowlist for `Planner` and `Speech` (applies on `Mcp` and `LiveStart`).
    /// Local targets are always allowed; literal `"*"` opts out; empty blocks
    /// hosted requests.
    pub allowed_providers: Vec<String>,
    /// Allowlist for `Decider` (applies on `Mcp` and `LiveStart`). Local
    /// targets are always allowed; literal `"*"` opts out; empty blocks hosted
    /// requests.
    pub allowed_deciders: Vec<String>,
    /// When `true` and the active planner is local, hosted `Decider` and
    /// `Speech` calls are blocked unless explicitly listed in
    /// `named_hosted_deciders` / `named_hosted_speech`. When
    /// `planner_locality` is `Unknown`, hosted `Decider` and `Speech` calls
    /// fail closed.
    pub keep_local: bool,
    /// Locality of the active planner. For [`EgressRole::Planner`], declaring
    /// `Local` for a hosted endpoint or `Hosted` for a local endpoint fails
    /// closed with [`EgressDenyReason::LocalityConflict`]; `Unknown` lets the
    /// planner check derive locality from `req.endpoint`. For
    /// [`EgressRole::Decider`] and [`EgressRole::Speech`] when `keep_local` is
    /// `true`, `Local` blocks hosted calls unless explicitly named and
    /// `Unknown` fails closed with [`EgressDenyReason::UnknownLocality`].
    pub planner_locality: PlannerLocality,
    /// CLI/bundled flag (`--only-named-hosted`): blocks any hosted request
    /// unless explicitly named in the role-specific `named_hosted_*` list.
    pub only_named_hosted: bool,
    pub named_hosted_planners: Vec<String>,
    pub named_hosted_deciders: Vec<String>,
    pub named_hosted_speech: Vec<String>,
}

/// Outgoing request metadata passed to [`check_egress`] / [`require_egress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EgressRequest<'a> {
    pub role: EgressRole,
    pub provider: &'a str,
    pub model: &'a str,
    pub endpoint: EgressEndpoint<'a>,
    /// Pre-known recipients passed through to `consent.json` (for direct
    /// providers such as `openai`, pass `&["openai"]`).
    pub recipients: &'a [&'a str],
}

/// Specific reason an outgoing request was blocked by the egress gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EgressDenyReason {
    InvalidProvider,
    UnknownLocality,
    LocalityConflict,
    CloudModelRequiresRemoteHost,
    AllowlistBlocked,
    KeepLocalBlockedHosted,
    HostedNotExplicitlyNamed,
    ConsentDenied(ConsentDenyReason),
}

impl fmt::Display for EgressDenyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProvider => f.write_str("invalid provider identifier"),
            Self::UnknownLocality => {
                f.write_str("endpoint locality is unknown or unverified (fail closed)")
            }
            Self::LocalityConflict => {
                f.write_str("planner_locality conflicts with the planner endpoint locality")
            }
            Self::CloudModelRequiresRemoteHost => {
                f.write_str("cloud model name requires a verified remote_host and consent record")
            }
            Self::AllowlistBlocked => {
                f.write_str("hosted provider is not permitted by allowlist for this request source")
            }
            Self::KeepLocalBlockedHosted => {
                f.write_str("keep_local blocked a hosted decider or speech request")
            }
            Self::HostedNotExplicitlyNamed => {
                f.write_str("only_named_hosted blocked an unnamed hosted request")
            }
            Self::ConsentDenied(reason) => write!(f, "consent denied: {reason}"),
        }
    }
}

/// Decision returned by [`check_egress`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EgressDecision {
    Allowed {
        is_local: bool,
        consent: ConsentDecision,
    },
    Blocked {
        reason: EgressDenyReason,
    },
}

impl EgressDecision {
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Evaluates allowlists (for `Mcp` / `LiveStart`), `keep_local`,
/// `only_named_hosted`, locality rules, and `consent.json` in one call. Never
/// panics and always fails closed.
///
/// Passing one check never skips another; every `EgressEndpoint::Network`
/// request must also pass [`require_consent`].
#[must_use]
pub fn check_egress(
    store: &dyn ConsentStore,
    policy: &EgressPolicy,
    req: &EgressRequest<'_>,
) -> EgressDecision {
    let provider_norm = match normalize_provider_id(req.provider) {
        Ok(p) => p,
        Err(_) => {
            return EgressDecision::Blocked {
                reason: EgressDenyReason::InvalidProvider,
            };
        }
    };

    let (is_local, check_network_consent) = match req.endpoint {
        EgressEndpoint::Unknown => {
            return EgressDecision::Blocked {
                reason: EgressDenyReason::UnknownLocality,
            };
        }
        EgressEndpoint::Offline => {
            if is_ollama_cloud_model_name(req.model) {
                return EgressDecision::Blocked {
                    reason: EgressDenyReason::CloudModelRequiresRemoteHost,
                };
            }
            if !is_builtin_offline_provider(req.role, &provider_norm) {
                return EgressDecision::Blocked {
                    reason: EgressDenyReason::UnknownLocality,
                };
            }
            (true, None)
        }
        EgressEndpoint::Network { base_url, locality } => {
            let target = match ConsentTarget::parse(&provider_norm, base_url) {
                Ok(t) => t,
                Err(ConsentError::CleartextRemoteNotAllowed) => {
                    return EgressDecision::Blocked {
                        reason: EgressDenyReason::ConsentDenied(
                            ConsentDenyReason::CleartextRemoteNotAllowed,
                        ),
                    };
                }
                Err(_) => {
                    return EgressDecision::Blocked {
                        reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::InvalidTarget),
                    };
                }
            };

            let is_local = match classify_network_locality(&target, req.model, locality) {
                Ok(local) => local,
                Err(reason) => return EgressDecision::Blocked { reason },
            };

            (is_local, Some((base_url, locality)))
        }
    };

    if req.role == EgressRole::Planner {
        match (policy.planner_locality, is_local) {
            (PlannerLocality::Local, false) | (PlannerLocality::Hosted, true) => {
                return EgressDecision::Blocked {
                    reason: EgressDenyReason::LocalityConflict,
                };
            }
            _ => {}
        }
    }

    if !is_local {
        // 1) keep_local applies to Decider and Speech regardless of RequestSource.
        if policy.keep_local && matches!(req.role, EgressRole::Decider | EgressRole::Speech) {
            match policy.planner_locality {
                PlannerLocality::Unknown => {
                    return EgressDecision::Blocked {
                        reason: EgressDenyReason::UnknownLocality,
                    };
                }
                PlannerLocality::Local => {
                    if !matches_named_list(
                        role_named_list(policy, req.role),
                        &provider_norm,
                        req.model,
                    ) {
                        return EgressDecision::Blocked {
                            reason: EgressDenyReason::KeepLocalBlockedHosted,
                        };
                    }
                }
                PlannerLocality::Hosted => {}
            }
        }

        // 2) --only-named-hosted applies to all roles regardless of RequestSource.
        if policy.only_named_hosted
            && !matches_named_list(role_named_list(policy, req.role), &provider_norm, req.model)
        {
            return EgressDecision::Blocked {
                reason: EgressDenyReason::HostedNotExplicitlyNamed,
            };
        }

        // 3) Allowlist applies on Mcp and LiveStart (Speech reuses allowed_providers).
        if policy.source.enforces_allowlist() {
            let allowlist = match req.role {
                EgressRole::Planner | EgressRole::Speech => &policy.allowed_providers,
                EgressRole::Decider => &policy.allowed_deciders,
            };
            if !matches_allowlist(allowlist, &provider_norm, req.model) {
                return EgressDecision::Blocked {
                    reason: EgressDenyReason::AllowlistBlocked,
                };
            }
        }
    }

    // 4) Always verify consent.json for every Network request regardless of RequestSource.
    let consent = match check_network_consent {
        Some((base_url, locality)) => match require_consent(
            store,
            &provider_norm,
            base_url,
            req.model,
            locality,
            req.recipients,
        ) {
            Ok(c) => c,
            Err(reason) => {
                return EgressDecision::Blocked {
                    reason: EgressDenyReason::ConsentDenied(reason),
                };
            }
        },
        None => ConsentDecision::NotNeededLocal,
    };

    EgressDecision::Allowed { is_local, consent }
}

/// Convenience wrapper for P1 that converts a blocked [`EgressDecision`] into
/// `Err(EgressDenyReason)`.
pub fn require_egress(
    store: &dyn ConsentStore,
    policy: &EgressPolicy,
    req: &EgressRequest<'_>,
) -> Result<EgressDecision, EgressDenyReason> {
    match check_egress(store, policy, req) {
        EgressDecision::Blocked { reason } => Err(reason),
        allowed => Ok(allowed),
    }
}

fn classify_network_locality(
    target: &ConsentTarget,
    model: &str,
    locality: &OllamaLocality,
) -> Result<bool, EgressDenyReason> {
    if !target.is_loopback() {
        return Ok(false);
    }

    if target.provider() == "ollama" {
        if model.trim().is_empty() {
            return Err(EgressDenyReason::ConsentDenied(
                ConsentDenyReason::MissingModel,
            ));
        }
        return match locality {
            OllamaLocality::Unknown => Err(EgressDenyReason::UnknownLocality),
            OllamaLocality::Remote(_) => Ok(false),
            OllamaLocality::Local => {
                if is_ollama_cloud_model_name(model) {
                    Err(EgressDenyReason::CloudModelRequiresRemoteHost)
                } else {
                    Ok(true)
                }
            }
        };
    }

    if matches!(locality, OllamaLocality::Remote(_)) {
        return Ok(false);
    }
    if is_ollama_cloud_model_name(model) {
        return Err(EgressDenyReason::CloudModelRequiresRemoteHost);
    }
    Ok(true)
}

fn is_builtin_offline_provider(role: EgressRole, provider_norm: &str) -> bool {
    match role {
        EgressRole::Planner => matches!(provider_norm, "demo" | "fake"),
        EgressRole::Decider => matches!(provider_norm, "local" | "fake"),
        EgressRole::Speech => matches!(
            provider_norm,
            "off"
                | "none"
                | "sapi"
                | "winrt"
                | "parakeet"
                | "canary"
                | "whisper"
                | "onnx"
                | "local"
        ),
    }
}

fn role_named_list(policy: &EgressPolicy, role: EgressRole) -> &[String] {
    match role {
        EgressRole::Planner => &policy.named_hosted_planners,
        EgressRole::Decider => &policy.named_hosted_deciders,
        EgressRole::Speech => &policy.named_hosted_speech,
    }
}

fn matches_allowlist(list: &[String], provider_norm: &str, model: &str) -> bool {
    let model_norm = model.trim().to_ascii_lowercase();
    let full = format!("{provider_norm}:{model_norm}");
    list.iter().any(|raw| {
        let entry = raw.trim().to_ascii_lowercase();
        entry == "*" || entry == provider_norm || (!model_norm.is_empty() && entry == full)
    })
}

fn matches_named_list(list: &[String], provider_norm: &str, model: &str) -> bool {
    let model_norm = model.trim().to_ascii_lowercase();
    let full = format!("{provider_norm}:{model_norm}");
    // Intentionally rejects "*" — only_named_hosted / keep_local require naming the service.
    list.iter().any(|raw| {
        let entry = raw.trim().to_ascii_lowercase();
        entry == provider_norm || (!model_norm.is_empty() && entry == full)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consent::{MemoryConsentStore, record_consent};

    const ALL_SOURCES: [RequestSource; 4] = [
        RequestSource::Interactive,
        RequestSource::Cli,
        RequestSource::Mcp,
        RequestSource::LiveStart,
    ];

    fn base_policy(source: RequestSource) -> EgressPolicy {
        EgressPolicy {
            source,
            allowed_providers: Vec::new(),
            allowed_deciders: Vec::new(),
            keep_local: false,
            planner_locality: PlannerLocality::Hosted,
            only_named_hosted: false,
            named_hosted_planners: Vec::new(),
            named_hosted_deciders: Vec::new(),
            named_hosted_speech: Vec::new(),
        }
    }

    fn consented_openai_store() -> MemoryConsentStore {
        let store = MemoryConsentStore::new();
        record_consent(
            &store,
            "openai",
            "https://api.openai.com",
            &["openai"],
            1_798_620_000,
        )
        .expect("record openai");
        store
    }

    #[test]
    fn allowlist_applies_only_to_mcp_and_live_start_and_speech_reuses_allowed_providers() {
        let store = consented_openai_store();

        for role in [EgressRole::Planner, EgressRole::Speech] {
            let req = EgressRequest {
                role,
                provider: "openai",
                model: "gpt-test",
                endpoint: EgressEndpoint::Network {
                    base_url: "https://api.openai.com",
                    locality: &OllamaLocality::Unknown,
                },
                recipients: &["openai"],
            };

            // Interactive and Cli bypass allowlist (still checked against consent.json).
            for source in [RequestSource::Interactive, RequestSource::Cli] {
                assert!(check_egress(&store, &base_policy(source), &req).is_allowed());
            }

            // Mcp and LiveStart block hosted requests on empty allowlist.
            for source in [RequestSource::Mcp, RequestSource::LiveStart] {
                assert_eq!(
                    check_egress(&store, &base_policy(source), &req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::AllowlistBlocked
                    },
                    "{source:?} must block hosted {role:?} on empty allowlist"
                );

                // Partial substring must not match.
                let mut sub = base_policy(source);
                sub.allowed_providers = vec!["open".to_owned()];
                assert_eq!(
                    check_egress(&store, &sub, &req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::AllowlistBlocked
                    }
                );

                // Exact provider matches (and Speech reuses allowed_providers).
                let mut exact = base_policy(source);
                exact.allowed_providers = vec!["OpenAI".to_owned()];
                assert!(check_egress(&store, &exact, &req).is_allowed());

                // Exact provider:model matches.
                let mut exact_model = base_policy(source);
                exact_model.allowed_providers = vec!["openai:gpt-test".to_owned()];
                assert!(check_egress(&store, &exact_model, &req).is_allowed());

                // Literal "*" opts out of allowlist.
                let mut star = base_policy(source);
                star.allowed_providers = vec!["*".to_owned()];
                assert!(check_egress(&store, &star, &req).is_allowed());
            }
        }

        // Decider uses allowed_deciders (not allowed_providers).
        let dec_req = EgressRequest {
            role: EgressRole::Decider,
            provider: "openai",
            model: "gpt-decide",
            endpoint: EgressEndpoint::Network {
                base_url: "https://api.openai.com",
                locality: &OllamaLocality::Unknown,
            },
            recipients: &["openai"],
        };
        let mut only_prov = base_policy(RequestSource::Mcp);
        only_prov.allowed_providers = vec!["*".to_owned()];
        assert_eq!(
            check_egress(&store, &only_prov, &dec_req),
            EgressDecision::Blocked {
                reason: EgressDenyReason::AllowlistBlocked
            }
        );
        only_prov.allowed_deciders = vec!["openai".to_owned()];
        assert!(check_egress(&store, &only_prov, &dec_req).is_allowed());

        // Local requests are always allowed even when allowlists are empty.
        let mut local_policy = base_policy(RequestSource::Mcp);
        local_policy.planner_locality = PlannerLocality::Local;
        let local_req = EgressRequest {
            role: EgressRole::Planner,
            provider: "demo",
            model: "demo",
            endpoint: EgressEndpoint::Offline,
            recipients: &[],
        };
        assert!(check_egress(&store, &local_policy, &local_req).is_allowed());
    }

    #[test]
    fn allowlist_matches_provider_only_while_consent_checks_recipients() {
        let store = MemoryConsentStore::new();
        record_consent(
            &store,
            "openrouter",
            "https://openrouter.ai",
            &["openrouter", "anthropic"],
            1_798_620_000,
        )
        .expect("record openrouter");

        let mut policy = base_policy(RequestSource::Mcp);
        policy.allowed_providers = vec!["openrouter".to_owned()];

        let ok_req = EgressRequest {
            role: EgressRole::Planner,
            provider: "openrouter",
            model: "anthropic/claude-test",
            endpoint: EgressEndpoint::Network {
                base_url: "https://openrouter.ai",
                locality: &OllamaLocality::Unknown,
            },
            recipients: &["openrouter", "anthropic"],
        };
        assert!(check_egress(&store, &policy, &ok_req).is_allowed());

        let new_recip_req = EgressRequest {
            recipients: &["openrouter", "anthropic", "bedrock"],
            ..ok_req
        };
        assert_eq!(
            check_egress(&store, &policy, &new_recip_req),
            EgressDecision::Blocked {
                reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::NewRecipient)
            }
        );
    }

    #[test]
    fn no_request_source_can_skip_consent_keep_local_or_only_named_hosted() {
        // 1) Missing consent or changed host blocks ALL 4 RequestSource variants,
        //    even with wildcard allowlist and explicitly named hosted entries.
        let empty_store = MemoryConsentStore::new();
        let openai_store = consented_openai_store();
        for source in ALL_SOURCES {
            let mut permissive = base_policy(source);
            permissive.allowed_providers = vec!["*".to_owned()];
            permissive.allowed_deciders = vec!["*".to_owned()];
            permissive.named_hosted_planners = vec!["openai".to_owned()];
            permissive.named_hosted_deciders = vec!["openai".to_owned()];
            permissive.named_hosted_speech = vec!["openai".to_owned()];

            let req = EgressRequest {
                role: EgressRole::Planner,
                provider: "openai",
                model: "gpt-test",
                endpoint: EgressEndpoint::Network {
                    base_url: "https://api.openai.com",
                    locality: &OllamaLocality::Unknown,
                },
                recipients: &["openai"],
            };
            assert_eq!(
                check_egress(&empty_store, &permissive, &req),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::MissingFile)
                },
                "{source:?} skipped missing consent"
            );

            let changed_host_req = EgressRequest {
                endpoint: EgressEndpoint::Network {
                    base_url: "https://proxy.example.com",
                    locality: &OllamaLocality::Unknown,
                },
                ..req
            };
            assert_eq!(
                check_egress(&openai_store, &permissive, &changed_host_req),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::HostChanged)
                },
                "{source:?} skipped changed host"
            );

            // 2) keep_local blocks hosted decider & speech for ALL 4 sources when planner is Local.
            for role in [EgressRole::Decider, EgressRole::Speech] {
                let mut keep = base_policy(source);
                keep.allowed_providers = vec!["*".to_owned()];
                keep.allowed_deciders = vec!["*".to_owned()];
                keep.keep_local = true;
                keep.planner_locality = PlannerLocality::Local;

                let role_req = EgressRequest { role, ..req };
                assert_eq!(
                    check_egress(&openai_store, &keep, &role_req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::KeepLocalBlockedHosted
                    },
                    "{source:?} skipped keep_local for {role:?}"
                );

                // Unknown planner_locality also fails closed.
                keep.planner_locality = PlannerLocality::Unknown;
                assert_eq!(
                    check_egress(&openai_store, &keep, &role_req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::UnknownLocality
                    }
                );

                // Explicitly naming the hosted role satisfies keep_local (consent still required).
                keep.planner_locality = PlannerLocality::Local;
                keep.named_hosted_deciders = vec!["openai".to_owned()];
                keep.named_hosted_speech = vec!["openai".to_owned()];
                assert!(check_egress(&openai_store, &keep, &role_req).is_allowed());
                assert_eq!(
                    check_egress(&empty_store, &keep, &role_req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::MissingFile)
                    }
                );
            }

            // 3) only_named_hosted blocks unnamed hosted calls for ALL 4 sources,
            //    never accepts "*", and is role-scoped.
            let mut named = base_policy(source);
            named.allowed_providers = vec!["*".to_owned()];
            named.allowed_deciders = vec!["*".to_owned()];
            named.only_named_hosted = true;
            named.named_hosted_planners = vec!["*".to_owned()];
            assert_eq!(
                check_egress(&openai_store, &named, &req),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::HostedNotExplicitlyNamed
                },
                "{source:?} accepted wildcard or skipped only_named_hosted"
            );

            // Naming openai as planner does NOT authorize openai for speech or decider.
            named.named_hosted_planners = vec!["openai".to_owned()];
            assert!(check_egress(&openai_store, &named, &req).is_allowed());
            for role in [EgressRole::Decider, EgressRole::Speech] {
                let role_req = EgressRequest { role, ..req };
                assert_eq!(
                    check_egress(&openai_store, &named, &role_req),
                    EgressDecision::Blocked {
                        reason: EgressDenyReason::HostedNotExplicitlyNamed
                    },
                    "{source:?} leaked planner name to {role:?}"
                );
            }
        }
    }

    #[test]
    fn blocks_unknown_locality_offline_spoofing_cleartext_and_ollama_cloud_models() {
        let store = MemoryConsentStore::new();
        let policy = base_policy(RequestSource::Interactive);

        // EgressEndpoint::Unknown fails closed.
        assert_eq!(
            require_egress(
                &store,
                &policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "demo",
                    model: "demo",
                    endpoint: EgressEndpoint::Unknown,
                    recipients: &[],
                }
            ),
            Err(EgressDenyReason::UnknownLocality)
        );

        // Network-capable IDs cannot claim Offline.
        for (role, provider) in [
            (EgressRole::Planner, "openai"),
            (EgressRole::Planner, "ollama"),
            (EgressRole::Planner, "lmstudio"),
            (EgressRole::Decider, "nemotron"),
            (EgressRole::Speech, "whisper-local"),
            (EgressRole::Speech, "openai"),
        ] {
            assert_eq!(
                check_egress(
                    &store,
                    &policy,
                    &EgressRequest {
                        role,
                        provider,
                        model: "m",
                        endpoint: EgressEndpoint::Offline,
                        recipients: &[],
                    }
                ),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::UnknownLocality
                },
                "{provider} ({role:?}) must not pass as Offline"
            );
        }

        // Known offline backends with normal model names succeed.
        let mut offline_policy = policy.clone();
        offline_policy.planner_locality = PlannerLocality::Local;
        for (role, provider, model) in [
            (EgressRole::Planner, "demo", "demo"),
            (EgressRole::Planner, "fake", "fixture"),
            (EgressRole::Decider, "local", "heuristic"),
            (EgressRole::Speech, "off", ""),
            (EgressRole::Speech, "sapi", "en-us"),
            (EgressRole::Speech, "parakeet", "tdt"),
        ] {
            assert!(
                check_egress(
                    &store,
                    &offline_policy,
                    &EgressRequest {
                        role,
                        provider,
                        model,
                        endpoint: EgressEndpoint::Offline,
                        recipients: &[],
                    }
                )
                .is_allowed()
            );
        }

        // Cloud model name rejected even on Offline.
        assert_eq!(
            check_egress(
                &store,
                &policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "fake",
                    model: "foo-cloud:latest",
                    endpoint: EgressEndpoint::Offline,
                    recipients: &[],
                }
            ),
            EgressDecision::Blocked {
                reason: EgressDenyReason::CloudModelRequiresRemoteHost
            }
        );

        // Ollama loopback: Unknown -> blocked; :cloud / -cloud / -cloud:latest -> blocked;
        // Remote(host) -> hosted (must pass allowlist, only_named_hosted, and remote consent).
        let mcp_policy = EgressPolicy {
            source: RequestSource::Mcp,
            allowed_providers: Vec::new(),
            allowed_deciders: Vec::new(),
            keep_local: true,
            planner_locality: PlannerLocality::Local,
            only_named_hosted: true,
            named_hosted_planners: Vec::new(),
            named_hosted_deciders: Vec::new(),
            named_hosted_speech: Vec::new(),
        };
        assert_eq!(
            check_egress(
                &store,
                &mcp_policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "ollama",
                    model: "llama3.2:latest",
                    endpoint: EgressEndpoint::Network {
                        base_url: "http://127.0.0.1:11434",
                        locality: &OllamaLocality::Unknown,
                    },
                    recipients: &["ollama"],
                }
            ),
            EgressDecision::Blocked {
                reason: EgressDenyReason::UnknownLocality
            }
        );
        for cloud_model in [
            "gemma4:cloud",
            "qwen3:480b-cloud",
            "my-cloud:latest",
            "gemma4:cloud\u{200b}",
            "qwen3:480b-cloud\u{feff}",
            "my-cloud\u{202e}:latest",
        ] {
            assert_eq!(
                check_egress(
                    &store,
                    &mcp_policy,
                    &EgressRequest {
                        role: EgressRole::Planner,
                        provider: "ollama",
                        model: cloud_model,
                        endpoint: EgressEndpoint::Network {
                            base_url: "http://127.0.0.1:11434",
                            locality: &OllamaLocality::Local,
                        },
                        recipients: &["ollama"],
                    }
                ),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::CloudModelRequiresRemoteHost
                }
            );
        }

        // Verified local Ollama passes even under strict Mcp + keep_local + only_named_hosted.
        assert_eq!(
            check_egress(
                &store,
                &mcp_policy,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "ollama",
                    model: "llama3.2:latest",
                    endpoint: EgressEndpoint::Network {
                        base_url: "http://127.0.0.1:11434",
                        locality: &OllamaLocality::Local,
                    },
                    recipients: &["ollama"],
                }
            ),
            EgressDecision::Allowed {
                is_local: true,
                consent: ConsentDecision::NotNeededLocal,
            }
        );

        // Aliased cloud model on loopback Ollama is NOT local: blocked by only_named_hosted,
        // then allowlist, then missing remote consent (even if loopback consent exists).
        record_consent(
            &store,
            "ollama",
            "http://127.0.0.1:11434",
            &["ollama"],
            1_798_620_000,
        )
        .expect("local record");
        let aliased_req = EgressRequest {
            role: EgressRole::Planner,
            provider: "ollama",
            model: "my-alias",
            endpoint: EgressEndpoint::Network {
                base_url: "http://127.0.0.1:11434",
                locality: &OllamaLocality::Remote("https://ollama.com".to_owned()),
            },
            recipients: &["ollama"],
        };
        let mut aliased_policy = mcp_policy.clone();
        aliased_policy.planner_locality = PlannerLocality::Hosted;
        assert_eq!(
            check_egress(&store, &aliased_policy, &aliased_req),
            EgressDecision::Blocked {
                reason: EgressDenyReason::HostedNotExplicitlyNamed
            }
        );
        let mut p2 = aliased_policy;
        p2.named_hosted_planners = vec!["ollama".to_owned()];
        assert_eq!(
            check_egress(&store, &p2, &aliased_req),
            EgressDecision::Blocked {
                reason: EgressDenyReason::AllowlistBlocked
            }
        );
        p2.allowed_providers = vec!["ollama".to_owned()];
        assert_eq!(
            check_egress(&store, &p2, &aliased_req),
            EgressDecision::Blocked {
                reason: EgressDenyReason::ConsentDenied(ConsentDenyReason::HostChanged)
            }
        );
        record_consent(
            &store,
            "ollama",
            "https://ollama.com",
            &["ollama"],
            1_798_620_010,
        )
        .expect("cloud record");
        assert!(matches!(
            check_egress(&store, &p2, &aliased_req),
            EgressDecision::Allowed {
                is_local: false,
                ..
            }
        ));

        // Non-loopback cleartext http:// is blocked.
        assert_eq!(
            check_egress(
                &store,
                &policy,
                &EgressRequest {
                    role: EgressRole::Speech,
                    provider: "openai",
                    model: "gpt-4o-mini-transcribe",
                    endpoint: EgressEndpoint::Network {
                        base_url: "http://api.openai.com",
                        locality: &OllamaLocality::Unknown,
                    },
                    recipients: &["openai"],
                }
            ),
            EgressDecision::Blocked {
                reason: EgressDenyReason::ConsentDenied(
                    ConsentDenyReason::CleartextRemoteNotAllowed
                )
            }
        );
    }

    #[test]
    fn rejects_conflicting_planner_locality_and_endpoint_locality() {
        let store = consented_openai_store();

        // 1) Planner claims Local while endpoint is hosted (even with keep_local = false and consent).
        let mut claim_local = base_policy(RequestSource::Interactive);
        claim_local.planner_locality = PlannerLocality::Local;
        let hosted_planner = EgressRequest {
            role: EgressRole::Planner,
            provider: "openai",
            model: "gpt-test",
            endpoint: EgressEndpoint::Network {
                base_url: "https://api.openai.com",
                locality: &OllamaLocality::Unknown,
            },
            recipients: &["openai"],
        };
        assert_eq!(
            check_egress(&store, &claim_local, &hosted_planner),
            EgressDecision::Blocked {
                reason: EgressDenyReason::LocalityConflict
            }
        );

        // Same conflict for aliased Ollama cloud model on loopback.
        let aliased_ollama = EgressRequest {
            role: EgressRole::Planner,
            provider: "ollama",
            model: "my-alias",
            endpoint: EgressEndpoint::Network {
                base_url: "http://127.0.0.1:11434",
                locality: &OllamaLocality::Remote("https://ollama.com".to_owned()),
            },
            recipients: &["ollama"],
        };
        assert_eq!(
            check_egress(&store, &claim_local, &aliased_ollama),
            EgressDecision::Blocked {
                reason: EgressDenyReason::LocalityConflict
            }
        );

        // 2) Planner claims Hosted while endpoint is Local (Offline or verified local Ollama).
        let claim_hosted = base_policy(RequestSource::Interactive);
        for local_planner in [
            EgressRequest {
                role: EgressRole::Planner,
                provider: "demo",
                model: "demo",
                endpoint: EgressEndpoint::Offline,
                recipients: &[],
            },
            EgressRequest {
                role: EgressRole::Planner,
                provider: "ollama",
                model: "llama3.2:latest",
                endpoint: EgressEndpoint::Network {
                    base_url: "http://127.0.0.1:11434",
                    locality: &OllamaLocality::Local,
                },
                recipients: &["ollama"],
            },
        ] {
            assert_eq!(
                check_egress(&store, &claim_hosted, &local_planner),
                EgressDecision::Blocked {
                    reason: EgressDenyReason::LocalityConflict
                }
            );
        }

        // 3) Planner with planner_locality == Unknown derives locality from req.endpoint.
        let mut unknown_planner = base_policy(RequestSource::Interactive);
        unknown_planner.planner_locality = PlannerLocality::Unknown;
        assert!(check_egress(&store, &unknown_planner, &hosted_planner).is_allowed());
        assert!(
            check_egress(
                &store,
                &unknown_planner,
                &EgressRequest {
                    role: EgressRole::Planner,
                    provider: "demo",
                    model: "demo",
                    endpoint: EgressEndpoint::Offline,
                    recipients: &[],
                }
            )
            .is_allowed()
        );

        // 4) On Decider/Speech with keep_local = true:
        //    - planner_locality = Local + Remote(host) on loopback -> KeepLocalBlockedHosted.
        //    - planner_locality = Unknown + hosted -> UnknownLocality, + local -> Allowed.
        let mut keep_local = base_policy(RequestSource::Interactive);
        keep_local.keep_local = true;
        keep_local.planner_locality = PlannerLocality::Local;
        assert_eq!(
            check_egress(
                &store,
                &keep_local,
                &EgressRequest {
                    role: EgressRole::Decider,
                    provider: "nemotron",
                    model: "m",
                    endpoint: EgressEndpoint::Network {
                        base_url: "http://127.0.0.1:9000",
                        locality: &OllamaLocality::Remote("https://example.com".to_owned()),
                    },
                    recipients: &["nemotron"],
                }
            ),
            EgressDecision::Blocked {
                reason: EgressDenyReason::KeepLocalBlockedHosted
            }
        );

        keep_local.planner_locality = PlannerLocality::Unknown;
        assert_eq!(
            check_egress(
                &store,
                &keep_local,
                &EgressRequest {
                    role: EgressRole::Speech,
                    provider: "openai",
                    model: "gpt-4o-mini-transcribe",
                    endpoint: EgressEndpoint::Network {
                        base_url: "https://api.openai.com",
                        locality: &OllamaLocality::Unknown,
                    },
                    recipients: &["openai"],
                }
            ),
            EgressDecision::Blocked {
                reason: EgressDenyReason::UnknownLocality
            }
        );
        assert!(
            check_egress(
                &store,
                &keep_local,
                &EgressRequest {
                    role: EgressRole::Speech,
                    provider: "off",
                    model: "",
                    endpoint: EgressEndpoint::Offline,
                    recipients: &[],
                }
            )
            .is_allowed()
        );
    }
}
