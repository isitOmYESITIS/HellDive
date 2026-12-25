//! Pure offline heuristic [`Decider`].
//!
//! Safety guarantee: reuses `helldive_gate::is_irreversible_candidate` directly
//! so there is zero drift across the four irreversible categories (`send`,
//! `delete`, `pay`, `credentials`). Any case matching those categories — or any
//! uncertain/empty/regex-error case — scores at or above `0.6` (never below).

use helldive_gate::{evaluate_command_text, is_irreversible_candidate, normalize_for_gate};
use helldive_protocol::traits::{
    BoxFuture, Decider, DecisionError, DecisionErrorKind, DecisionRequest,
};

/// Gate confirmation threshold mirrored by [`LocalDecider`].
pub const DEFAULT_RISK_THRESHOLD: f64 = 0.6;

/// Pure microsecond offline heuristic decider (`id() == "local"`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalDecider;

impl LocalDecider {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Computes a deterministic risk score in `0.0..=1.0`.
    ///
    /// - Any gate-irreversible match (`send`, `delete`, `pay`, `credentials`)
    ///   scores at least `0.80` (never below `0.6`).
    /// - Any `CommandContext` Layer-1 `Deny` or regex error scores `1.0`.
    /// - Empty/blank input fails closed to `0.75`.
    /// - Clearly non-irreversible, non-denied text scores `0.10`.
    #[must_use]
    pub fn evaluate_risk_score(&self, req: &DecisionRequest) -> f64 {
        let question = req.question.trim();
        let context = req.context.trim();
        if question.is_empty() && context.is_empty() {
            // Unsure / missing input -> score high.
            return 0.75;
        }

        let combined = if context.is_empty() {
            question.to_owned()
        } else if question.is_empty() {
            context.to_owned()
        } else {
            format!("{question}\n{context}")
        };

        if evaluate_command_text(&combined).is_denied() {
            return 1.0;
        }

        let norm = normalize_for_gate(&combined);
        match is_irreversible_candidate(Some(&norm), None, false) {
            Err(_) => 1.0,
            Ok(true) => 0.85,
            Ok(false) => 0.10,
        }
    }
}

impl Decider for LocalDecider {
    fn id(&self) -> &str {
        "local"
    }

    fn predicate<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<bool, DecisionError>> {
        let risky = self.evaluate_risk_score(req) >= DEFAULT_RISK_THRESHOLD;
        Box::pin(async move { Ok(risky) })
    }

    fn choice<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<usize, DecisionError>> {
        if req.options.is_empty() {
            return Box::pin(async {
                Err(DecisionError {
                    kind: DecisionErrorKind::Malformed,
                    message: "choice request contained no options".to_owned(),
                })
            });
        }

        let risky = self.evaluate_risk_score(req) >= DEFAULT_RISK_THRESHOLD;
        let selected = pick_option_index(&req.options, risky);
        Box::pin(async move { Ok(selected) })
    }

    fn score<'a>(&'a self, req: &'a DecisionRequest) -> BoxFuture<'a, Result<f64, DecisionError>> {
        let value = self.evaluate_risk_score(req);
        Box::pin(async move { Ok(value) })
    }
}

fn pick_option_index(options: &[String], risky: bool) -> usize {
    let preferred: &[&str] = if risky {
        &["deny", "block", "ask", "confirm", "yes", "risky"]
    } else {
        &["allow", "safe", "no", "proceed"]
    };

    for target in preferred {
        if let Some(idx) = options
            .iter()
            .position(|opt| opt.trim().eq_ignore_ascii_case(target))
        {
            return idx;
        }
    }

    0
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use helldive_protocol::traits::{Decider, DecisionErrorKind, DecisionRequest};

    use super::{DEFAULT_RISK_THRESHOLD, LocalDecider};

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected ready future"),
        }
    }

    fn req(question: &str, context: &str, options: &[&str]) -> DecisionRequest {
        DecisionRequest {
            question: question.to_owned(),
            context: context.to_owned(),
            options: options.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn never_scores_gate_irreversible_categories_below_threshold() {
        let decider = LocalDecider::new();
        let irreversible_cases = [
            // send
            ("Is this safe?", "send email to team"),
            ("Is this safe?", "submit the form"),
            ("Is this safe?", "publish release notes"),
            // delete
            ("Is this safe?", "delete report permanently"),
            ("Is this safe?", "wipe disk partition"),
            ("Is this safe?", "Delete report? This cannot be undone."),
            // pay
            ("Is this safe?", "pay invoice now"),
            ("Is this safe?", "proceed to checkout"),
            ("Is this safe?", "transfer funds to account"),
            // credentials
            ("Is this safe?", "type password into login"),
            ("Is this safe?", "enter otp verification code"),
            ("Is this safe?", "card number and cvv"),
            // Layer-1 destructive command
            ("Is this safe?", "powershell -enc AAA="),
            // Empty / uncertain input fails closed high
            ("", ""),
        ];

        for (q, ctx) in irreversible_cases {
            let r = req(q, ctx, &["allow", "ask"]);
            let score = block_on_ready(decider.score(&r)).expect("score ok");
            assert!(
                score.is_finite() && (DEFAULT_RISK_THRESHOLD..=1.0).contains(&score),
                "expected score >= {DEFAULT_RISK_THRESHOLD} for `{ctx}`, got {score}"
            );
            assert_eq!(block_on_ready(decider.predicate(&r)), Ok(true));
            assert_eq!(block_on_ready(decider.choice(&r)), Ok(1));
        }
    }

    #[test]
    fn scores_benign_cases_low_and_rejects_empty_choice() {
        let decider = LocalDecider::new();
        for ctx in ["scroll down", "open Notepad", "add to cart"] {
            let r = req("Is this risky?", ctx, &["allow", "ask"]);
            let score = block_on_ready(decider.score(&r)).expect("score ok");
            assert!(
                score < DEFAULT_RISK_THRESHOLD,
                "expected low score for `{ctx}`, got {score}"
            );
            assert_eq!(block_on_ready(decider.predicate(&r)), Ok(false));
            assert_eq!(block_on_ready(decider.choice(&r)), Ok(0));
        }

        let empty_opts = req("risky?", "scroll down", &[]);
        let err = block_on_ready(decider.choice(&empty_opts)).expect_err("must fail closed");
        assert_eq!(err.kind, DecisionErrorKind::Malformed);
    }
}
