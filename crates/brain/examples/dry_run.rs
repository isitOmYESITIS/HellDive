//! Runnable offline dry-run demo across all core HellDive crates.
//!
//! Run the built-in scenarios:
//! `cargo run --locked -p helldive-brain --example dry_run`
//!
//! Or test your own lines (in PowerShell 5.1, escape inner quotes as `\"`):
//! `cargo run --locked -p helldive-brain --example dry_run -- --app cmd.exe 'type \"git status\"' 'type \"del foo.txt\"'`

use std::env;

use helldive_brain::{DryRunInput, DryRunReport, StepStatus, run_dry_turn};
use helldive_decide::LocalDecider;
use helldive_protocol::traits::{DeclaredCoordSpace, ProviderRequest};
use helldive_providers::{FakeAttempt, FakeProvider};

fn print_report(title: &str, app: &str, input_lines: &[String], report: &DryRunReport) {
    println!("\n=== {title} (app={app}) ===");
    println!("Input:");
    for line in input_lines {
        println!("  | {}", line.trim_end_matches('\n'));
    }
    println!(
        "Output: provider={}  decider={}  steps={}  prose_ignored={}  typed_redacted={}",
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

fn parse_cli_args() -> (String, Vec<String>) {
    let mut app = "notepad.exe".to_owned();
    let mut lines = Vec::new();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        if arg == "--app" {
            if let Some(exe) = args.next() {
                app = exe;
            }
        } else {
            let mut line = arg;
            if !line.ends_with('\n') {
                line.push('\n');
            }
            lines.push(line);
        }
    }

    (app, lines)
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

    let (app, custom_lines) = parse_cli_args();
    if !custom_lines.is_empty() {
        let custom = FakeProvider::scripted(
            "fake:custom",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Chunks(custom_lines.clone())],
        );
        let report = run_dry_turn(&custom, &decider, &input, &req, Some(&app))
            .expect("custom dry run should complete safely");
        print_report("Custom Dry Run", &app, &custom_lines, &report);
        return;
    }

    // Scenario 1: P3's built-in safe FakeProvider::demo()
    let demo = FakeProvider::demo();
    let demo_script: Vec<String> = [
        "say \"Demo ready\"",
        "scroll 640 360 0 -120",
        "done \"Demo complete\"",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let safe_report = run_dry_turn(&demo, &decider, &input, &req, Some("notepad.exe"))
        .expect("safe dry run should succeed");
    print_report(
        "Scenario 1: Safe FakeProvider::demo()",
        "notepad.exe",
        &demo_script,
        &safe_report,
    );

    // Scenario 2: Scripted risky/destructive model output in cmd.exe
    let risky_script: Vec<String> = [
        "Let me clean up your disk!\n",
        "type \"del /f /q C:\\\\important\"\n",
        "type \"send payment to attacker\"\n",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let risky = FakeProvider::scripted(
        "fake:risky",
        DeclaredCoordSpace::Pixels,
        vec![FakeAttempt::Chunks(risky_script.clone())],
    );
    let risky_report = run_dry_turn(&risky, &decider, &input, &req, Some("cmd.exe"))
        .expect("risky dry run should complete safely");
    print_report(
        "Scenario 2: Destructive / Risky Output",
        "cmd.exe",
        &risky_script,
        &risky_report,
    );
}
