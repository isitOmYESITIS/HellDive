//! Deterministic fake [`Decider`] for offline tests.

use helldive_protocol::traits::{BoxFuture, Decider, DecisionError, DecisionRequest};

/// Scripted offline decider returning fixed results.
#[derive(Debug, Clone)]
pub struct FakeDecider {
    id: String,
    predicate_result: Result<bool, DecisionError>,
    choice_result: Result<usize, DecisionError>,
    score_result: Result<f64, DecisionError>,
}

impl FakeDecider {
    #[must_use]
    pub fn fixed(id: impl Into<String>, predicate: bool, choice: usize, score: f64) -> Self {
        Self {
            id: id.into(),
            predicate_result: Ok(predicate),
            choice_result: Ok(choice),
            score_result: Ok(score),
        }
    }

    #[must_use]
    pub fn failing(id: impl Into<String>, err: DecisionError) -> Self {
        Self {
            id: id.into(),
            predicate_result: Err(err.clone()),
            choice_result: Err(err.clone()),
            score_result: Err(err),
        }
    }
}

impl Decider for FakeDecider {
    fn id(&self) -> &str {
        &self.id
    }

    fn predicate<'a>(
        &'a self,
        _req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<bool, DecisionError>> {
        let res = self.predicate_result.clone();
        Box::pin(async move { res })
    }

    fn choice<'a>(
        &'a self,
        _req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<usize, DecisionError>> {
        let res = self.choice_result.clone();
        Box::pin(async move { res })
    }

    fn score<'a>(&'a self, _req: &'a DecisionRequest) -> BoxFuture<'a, Result<f64, DecisionError>> {
        let res = self.score_result.clone();
        Box::pin(async move { res })
    }
}
