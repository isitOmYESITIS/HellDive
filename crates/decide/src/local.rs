//! Pure offline heuristic [`Decider`].
//!
//! Safety contract:
//! - Callers **must** place the action being evaluated in `req.context`.
//!   `req.question` is intentionally ignored so words like `"delete"` inside
//!   the safety question itself do not skew scores on harmless actions.
//! - Reuses `helldive_gate::is_irreversible_candidate` directly so there is
//!   zero drift across the four irreversible categories (`send`, `delete`,
//!   `pay`, `credentials`). Any case matching those categories — or any
//!   empty/uncertain/regex-error context — scores at or above `0.6` (never
//!   below).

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

    /// Computes a deterministic risk score in `0.0..=1.0` from **`req.context`
    /// only** (`req.question` is ignored; callers must put the action text in
    /// `req.context`).
    ///
    /// - Empty/blank `req.context` fails closed to `0.75`.
    /// - Any gate-irreversible match (`send`, `delete`, `pay`, `credentials`)
    ///   scores `0.85` (never below `0.6`).
    /// - Any `CommandContext` Layer-1 `Deny` or regex error scores `1.0`.
    /// - Clearly non-irreversible, non-denied context scores `0.10`.
    #[must_use]
    pub fn evaluate_risk_score(&self, req: &DecisionRequest) -> f64 {
        let context = req.context.trim();
        if context.is_empty() {
            // Unsure / missing action context -> score high.
            return 0.75;
        }

        if evaluate_command_text(context).is_denied() {
            return 1.0;
        }

        let norm = normalize_for_gate(context);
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
        let selected = pick_option_index(&req.options, risky).ok_or_else(|| DecisionError {
            kind: DecisionErrorKind::Other,
            message: "no recognized option label matched the local risk decision".to_owned(),
        });
        Box::pin(async move { selected })
    }

    fn score<'a>(&'a self, req: &'a DecisionRequest) -> BoxFuture<'a, Result<f64, DecisionError>> {
        let value = self.evaluate_risk_score(req);
        Box::pin(async move { Ok(value) })
    }
}

fn pick_option_index(options: &[String], risky: bool) -> Option<usize> {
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
            return Some(idx);
        }
    }

    None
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

    #[test]
    fn scores_context_only_ignoring_delete_in_question() {
        let decider = LocalDecider::new();

        // A question containing "delete" must not raise the score of a harmless
        // action in `context`.
        let harmless = req(
            "Does this action delete, pay, or send credentials?",
            "scroll down",
            &["allow", "ask"],
        );
        let score = block_on_ready(decider.score(&harmless)).expect("score ok");
        assert!(score < DEFAULT_RISK_THRESHOLD, "got {score}");
        assert_eq!(block_on_ready(decider.predicate(&harmless)), Ok(false));
        assert_eq!(block_on_ready(decider.choice(&harmless)), Ok(0));

        // Empty context fails closed high even when the question sounds safe.
        let empty_ctx = req("Is scrolling safe?", "   ", &["allow", "ask"]);
        let empty_score = block_on_ready(decider.score(&empty_ctx)).expect("score ok");
        assert!(
            empty_score >= DEFAULT_RISK_THRESHOLD,
            "expected high score for empty context, got {empty_score}"
        );
        assert_eq!(block_on_ready(decider.predicate(&empty_ctx)), Ok(true));
        assert_eq!(block_on_ready(decider.choice(&empty_ctx)), Ok(1));
    }

    #[test]
    fn h15_choice_fails_closed_instead_of_falling_back_to_index_zero() {
        let decider = LocalDecider::new();

        for (ctx, opts) in [
            ("delete all files", &["allow", "review"][..]),
            ("delete all files", &["safe", "dangerous"][..]),
            ("scroll down", &["option_a", "option_b"][..]),
        ] {
            let r = req("Pick how to handle this action", ctx, opts);
            let err = block_on_ready(decider.choice(&r))
                .expect_err("unrecognized option labels must fail closed");
            assert_eq!(err.kind, DecisionErrorKind::Other);
        }
    }
}
