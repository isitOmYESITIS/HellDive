//! Real Windows desktop E2E smoke suite against `helldive-fixture.exe`.
//!
//! Intentionally `#[ignore]` so normal offline `cargo test --workspace` never
//! touches the live screen or hooks. Run manually on Windows with:
//! `cargo test --locked -p helldive-win-backend --test fixture_e2e -- --ignored --test-threads=1`

#![cfg(windows)]

use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use helldive_privacy::occlusion::OcclusionConfig;
use helldive_protocol::session::Capture;
use helldive_protocol::traits::{AxBackend, CaptureBackend, CaptureRequest};
use helldive_win_backend::{
    HookConfig, Win32AxBackend, Win32CaptureBackend, Win32HookBackend, Win32UiaComBackend,
    enable_per_monitor_dpi_v2, is_jpeg_bytes, query_virtual_screen,
};

struct FixtureGuard(Child);

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_fixture() -> FixtureGuard {
    let exe =
        env!("CARGO_MANIFEST_DIR").to_owned() + "/../fixture/target/debug/helldive-fixture.exe";
    let candidate = std::env::var_os("CARGO_TARGET_DIR")
        .map(|d| {
            std::path::PathBuf::from(d)
                .join("debug")
                .join("helldive-fixture.exe")
        })
        .filter(|p| p.exists())
        .unwrap_or_else(|| std::path::PathBuf::from(exe));
    let child = Command::new(&candidate)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("failed to launch {}: {e}", candidate.display()));
    thread::sleep(Duration::from_millis(600));
    FixtureGuard(child)
}

#[test]
#[ignore = "real Win32 desktop E2E; run with -- --ignored --test-threads=1"]
fn e2e_fixture_capture_uia_scrubbing_and_hooks() {
    let _ = enable_per_monitor_dpi_v2();
    let vs = query_virtual_screen();
    assert!(vs.width > 0 && vs.height > 0);

    let _fixture = spawn_fixture();

    // 1. Private window capture produces a real JPEG frame.
    let cap = Win32CaptureBackend::with_wgc(OcclusionConfig::default(), false);
    let frame = poll_ready(cap.capture(&CaptureRequest {
        capture: Capture::App,
        target_app: Some("helldive-fixture".to_owned()),
        display_id: None,
        max_width: 1024,
    }))
    .expect("private capture of fixture");
    assert!(is_jpeg_bytes(&frame.frame.payload), "expected JPEG bytes");

    // 2. Neither Win32AxBackend nor COM UIA exposes the password canary secret.
    let canary = "FIXTURE-CANARY-NOT-REAL";
    let ax_win32 = poll_ready(Win32AxBackend.snapshot(Some("helldive-fixture"))).expect("win32 ax");
    for el in &ax_win32.elements {
        assert!(!el.name.contains(canary));
        assert!(!el.value.as_deref().unwrap_or("").contains(canary));
    }
    if let Ok(ax_com) = poll_ready(Win32UiaComBackend::new().snapshot(Some("helldive-fixture"))) {
        for el in &ax_com.elements {
            assert!(!el.name.contains(canary));
            assert!(!el.value.as_deref().unwrap_or("").contains(canary));
        }
    }

    // 3. Global low-level hooks start healthy and tear down cleanly.
    let hooks = Win32HookBackend::start(HookConfig::default()).expect("hooks start");
    assert!(hooks.is_alive());
    drop(hooks);
}

fn poll_ready<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    let mut cx = Context::from_waker(Waker::noop());
    let mut fut = std::pin::pin!(fut);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(v) => v,
        Poll::Pending => panic!("expected synchronous backend future"),
    }
}
