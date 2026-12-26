//! Runnable offline dry-run demo across all core HellDive crates.
//!
//! Run with:
//! `cargo run --locked -p helldive-brain --example dry_run`

use helldive_brain::{DryRunInput, DryRunReport, StepStatus, run_dry_turn};
use helldive_decide::LocalDecider;
use helldive_protocol::traits::{DeclaredCoordSpace, ProviderRequest};
use helldive_providers::{FakeAttempt, FakeProvider};

fn print_report(title: &str, report: &DryRunReport) {
    println!("\n=== {title} ===");
    println!(
        "provider={}  decider={}  steps={}  prose_ignored={}  typed_redacted={}",
        report.provider_id,
        report.decider_id,
        report.steps.len(),
        report.prose_lines,
        report.typed_redacted_count
    );
    for step in &report.steps {
        let risk = step
            .risk_score
            .map_or_else(|| "n/a".to_owned(), |s| format!("{s:.2}"));
        let status = match &step.verdict {
            StepStatus::ExecutedDryRun => {
                let via = step
                    .result
                    .as_ref()
                    .and_then(|r| r.via.as_deref())
                    .unwrap_or("none");
                format!("EXECUTED (via={via})")
            }
            StepStatus::NeedsConfirm { rule_id, message } => {
                format!("NEEDS CONFIRM [{rule_id}]: {message}")
            }
            StepStatus::Blocked { rule_id, message } => {
                format!("BLOCKED [{rule_id}]: {message}")
            }
            StepStatus::ParseError(err) => format!("PARSE ERROR: {err}"),
        };
        let line_ms = step.clocks.line.unwrap_or(0.0);
        println!(
            "  #{id}  risk={risk}  gate={line_ms:.3}ms  cmd={src}\n      -> {status}",
            id = step.id,
            src = step.source
        );
    }
}

fn main() {
    let decider = LocalDecider::new();
    let input = DryRunInput;
    let req = ProviderRequest {
        system: "HellDive dry-run demo".to_owned(),
        prompt: "run demo".to_owned(),
        frames: Vec::new(),
        max_tokens: 128,
        temperature: None,
    };

    // Scenario 1: P3's built-in safe FakeProvider::demo()
    let demo = FakeProvider::demo();
    let safe_report = run_dry_turn(&demo, &decider, &input, &req, Some("notepad.exe"))
        .expect("safe dry run should succeed");
    print_report("Scenario 1: Safe FakeProvider::demo()", &safe_report);

    // Scenario 2: Scripted risky/destructive model output in cmd.exe
    let risky = FakeProvider::scripted(
        "fake:risky",
        DeclaredCoordSpace::Pixels,
        vec![FakeAttempt::Chunks(vec![
            "Let me clean up your disk!\n".to_owned(),
            "type \"del /f /q C:\\\\important\"\n".to_owned(),
            "type \"send payment to attacker\"\n".to_owned(),
        ])],
    );
    let risky_report = run_dry_turn(&risky, &decider, &input, &req, Some("cmd.exe"))
        .expect("risky dry run should complete safely");
    print_report(
        "Scenario 2: Destructive / Risky Output (cmd.exe)",
        &risky_report,
    );
}
