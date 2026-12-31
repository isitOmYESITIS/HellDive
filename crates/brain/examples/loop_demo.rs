//! Runnable multi-turn planner loop demo connecting P1, P2, and P3 crates.
//!
//! Run with:
//! `cargo run --locked -p helldive-brain --example loop_demo`

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicUsize, Ordering};

use helldive_brain::{PlannerConfig, PlannerDeps, StepStatus, run_session};
use helldive_decide::LocalDecider;
use helldive_privacy::{PrivacyRedactor, SharedRedactor};
use helldive_protocol::traits::{
    AxSnapshot, BoxFuture, DeclaredCoordSpace, HookEvent, Provider, ProviderError, ProviderRequest,
    ProviderTiming, StreamDelta,
};
use helldive_storage::SqliteTaskStore;
use helldive_storage::memory::SessionMemory;
use helldive_storage::notes::AppNotes;
use helldive_storage::task::{TaskOrigin, TaskStore};
use helldive_win_backend::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend};

struct ScriptedTurns {
    scripts: Vec<&'static str>,
    calls: AtomicUsize,
}

impl Provider for ScriptedTurns {
    fn id(&self) -> &str {
        "fake:multi"
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        DeclaredCoordSpace::Pixels
    }

    fn stream<'a>(
        &'a self,
        _req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        let text = self.scripts.get(idx).copied().unwrap_or("done \"end\"\n");
        let _ = on_delta(StreamDelta {
            text: text.to_owned(),
            offset: 0,
            attempt: 0,
        });
        Box::pin(async { Ok(ProviderTiming::default()) })
    }
}

fn main() {
    let decider = LocalDecider::new();
    let redactor = SharedRedactor::new(PrivacyRedactor::new());
    let mut store = SqliteTaskStore::open_in_memory(redactor.clone()).expect("in-memory sqlite");
    let mut memory = SessionMemory::default();
    let mut notes = AppNotes::default();
    notes
        .add("notepad.exe", "prefer ctrl+s")
        .expect("add app note");

    // Scenario 1: Normal 2-turn run ending in `done`.
    let provider = ScriptedTurns {
        scripts: vec![
            "say \"looking\"\nscroll 640 360 0 -100\n",
            "done \"all set\"\n",
        ],
        calls: AtomicUsize::new(0),
    };
    let capture = FakeCaptureBackend::default();
    let ax = FakeAxBackend::new(AxSnapshot {
        elements: Vec::new(),
        focus: None,
        unchanged: false,
        truncated: false,
    });
    let input = FakeInputBackend::new();
    let hooks = FakeHookBackend::new();
    let cfg = PlannerConfig {
        frontmost_exe: Some("notepad.exe".to_owned()),
        ..PlannerConfig::default()
    };
    let mut deps = PlannerDeps {
        provider: &provider,
        decider: &decider,
        capture: &capture,
        ax: &ax,
        input: &input,
        hooks: &hooks,
        overlay: None,
        store: Some(&mut store),
        redactor: Some(&redactor),
        app_notes: Some(&notes),
        memory: Some(&mut memory),
        logger: None,
    };

    let report = run_session(
        &cfg,
        "scroll and finish",
        TaskOrigin::User,
        false,
        &mut deps,
    );
    println!("=== Scenario 1: 2-Turn Planner Run ===");
    println!("stop_reason: {:?}", report.stop_reason);
    for turn in &report.turns {
        println!("  Turn {} (frame_sent={}):", turn.turn, turn.frame_sent);
        for step in &turn.steps {
            let status = match &step.verdict {
                StepStatus::ExecutedDryRun => "EXECUTED (dry-run)",
                StepStatus::NeedsConfirm { .. } => "NEEDS CONFIRM",
                StepStatus::Blocked { .. } => "BLOCKED",
                StepStatus::ParseError(_) => "PARSE ERROR",
            };
            println!("    #{}  {} -> {status}", step.id, step.source);
        }
    }
    if let Some(id) = report.task_id {
        let row = store.get(id).expect("read task").expect("row exists");
        println!("  SQLite task #{id}: status={:?}", row.status);
    }

    // Scenario 2: Escx2 emergency stop with a held key.
    let provider2 = ScriptedTurns {
        scripts: vec!["say \"never runs\"\n"],
        calls: AtomicUsize::new(0),
    };
    let input2 = FakeInputBackend::new();
    input2.push_held("shift");
    let hooks2 = FakeHookBackend::new();
    hooks2.push_event(HookEvent::EmergencyStop);
    let mut deps2 = PlannerDeps {
        provider: &provider2,
        decider: &decider,
        capture: &capture,
        ax: &ax,
        input: &input2,
        hooks: &hooks2,
        overlay: None,
        store: Some(&mut store),
        redactor: Some(&redactor),
        app_notes: None,
        memory: None,
        logger: None,
    };

    let report2 = run_session(&cfg, "stop me", TaskOrigin::User, false, &mut deps2);
    println!("\n=== Scenario 2: Escx2 Emergency Stop ===");
    println!("stop_reason:     {:?}", report2.stop_reason);
    println!("released_inputs: {:?}", report2.released_inputs);
    if let Some(id) = report2.task_id {
        let row = store.get(id).expect("read task").expect("row exists");
        println!("SQLite task #{id}: status={:?}", row.status);
    }
}
