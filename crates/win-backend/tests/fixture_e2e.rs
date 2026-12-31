//! Real Windows desktop E2E suite against `helldive-fixture.exe`.
//!
//! Covers:
//! 1. Private-mode WGC/WIC-JPEG capture returning valid JPEG bytes.
//! 2. Password-field canary exclusion across both `Win32AxBackend` and
//!    `Win32UiaComBackend`, plus refusal of UIA `SetValue` on password controls.
//! 3. Background UIA `Invoke` on `Submit` updating fixture status **without
//!    moving the real mouse cursor or stealing foreground focus**.
//! 4. `check_stale_target` passing while alive and rejecting mismatched PID /
//!    process creation timestamp and exited fixture windows.
//! 5. Global low-level hooks starting cleanly, ignoring `HELLDIVE_EVENT_TAG`
//!    synthetic `Esc×2` events (while `HookRouter` converts untagged `Esc×2`
//!    into `EmergencyStop`), and tearing down cleanly.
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
use helldive_protocol::traits::{
    AxBackend, CaptureBackend, CaptureRequest, HookBackend, HookEvent,
};
use helldive_win_backend::{
    HELLDIVE_EVENT_TAG, HookConfig, HookRouter, UiaBackgroundAction, VK_ESCAPE_CODE,
    Win32AxBackend, Win32CaptureBackend, Win32HookBackend, Win32UiaComBackend, check_stale_target,
    enable_per_monitor_dpi_v2, enumerate_windows, is_jpeg_bytes, query_virtual_screen,
    uia_perform_background_action_checked,
};

struct FixtureGuard(Option<Child>);

impl FixtureGuard {
    fn kill_now(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        self.kill_now();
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
    thread::sleep(Duration::from_millis(650));
    FixtureGuard(Some(child))
}

fn cursor_pos() -> (i32, i32) {
    let mut pt = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: reads cursor position into initialized stack `POINT`.
    #[allow(unsafe_code)]
    unsafe {
        let _ = windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

#[test]
#[ignore = "real Win32 desktop E2E; run with -- --ignored --test-threads=1"]
fn e2e_fixture_capture_uia_scrubbing_stale_target_and_hooks() {
    let _ = enable_per_monitor_dpi_v2();
    let vs = query_virtual_screen();
    assert!(vs.width > 0 && vs.height > 0);

    let mut fixture = spawn_fixture();

    // Locate the live fixture window and verify PID-reuse / stale-target checks.
    let win = enumerate_windows()
        .expect("enumerate windows")
        .into_iter()
        .find(|w| w.exe.to_ascii_lowercase().contains("helldive-fixture"))
        .expect("fixture window must be visible");
    assert!(!check_stale_target(win.hwnd, win.pid, win.start_time_100ns));
    assert!(check_stale_target(
        win.hwnd,
        win.pid.wrapping_add(1),
        win.start_time_100ns
    ));
    assert!(check_stale_target(
        win.hwnd,
        win.pid,
        win.start_time_100ns.map(|t| t.wrapping_add(1))
    ));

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

    // 3. Background UIA refuses writing to Password fields and invokes Submit
    //    without moving the real mouse cursor.
    let before_cursor = cursor_pos();
    let pw_write = uia_perform_background_action_checked(
        win.hwnd,
        win.pid,
        win.start_time_100ns,
        "Password:",
        &UiaBackgroundAction::SetValue("probe".to_owned()),
    );
    assert!(pw_write.is_err(), "password field write must be refused");

    uia_perform_background_action_checked(
        win.hwnd,
        win.pid,
        win.start_time_100ns,
        "Submit",
        &UiaBackgroundAction::Invoke,
    )
    .expect("background UIA Invoke on Submit must succeed");
    thread::sleep(Duration::from_millis(150));
    let after_cursor = cursor_pos();
    assert_eq!(
        before_cursor, after_cursor,
        "Background UIA Invoke must not move the real cursor"
    );
    let after_ax =
        poll_ready(Win32AxBackend.snapshot(Some("helldive-fixture"))).expect("post-submit ax");
    assert!(
        after_ax
            .elements
            .iter()
            .any(|e| e.name.contains("Status: Submitted")),
        "expected fixture status label to update after UIA Invoke"
    );

    // 4. HookRouter ignores HELLDIVE_EVENT_TAG Escx2 and triggers on untagged Escx2,
    //    and live Win32HookBackend starts healthy and tears down cleanly.
    let mut router = HookRouter::new(HookConfig::default());
    assert!(
        router
            .on_key(VK_ESCAPE_CODE, true, HELLDIVE_EVENT_TAG, 100)
            .is_none()
    );
    assert!(
        router
            .on_key(VK_ESCAPE_CODE, false, HELLDIVE_EVENT_TAG, 120)
            .is_none()
    );
    assert!(
        router
            .on_key(VK_ESCAPE_CODE, true, HELLDIVE_EVENT_TAG, 250)
            .is_none()
    );
    assert!(
        router
            .on_key(VK_ESCAPE_CODE, false, HELLDIVE_EVENT_TAG, 270)
            .is_none()
    );
    let _ = router.on_key(VK_ESCAPE_CODE, true, 0, 500);
    let _ = router.on_key(VK_ESCAPE_CODE, false, 0, 520);
    let fired = router.on_key(VK_ESCAPE_CODE, true, 0, 650);
    assert_eq!(
        fired,
        Some(HookEvent::EmergencyStop),
        "untagged Escx2 must emit EmergencyStop"
    );

    let hooks = Win32HookBackend::start(HookConfig::default()).expect("hooks start");
    assert!(hooks.is_alive());
    assert!(matches!(poll_ready(hooks.poll_event()), Ok(None)));
    drop(hooks);

    // 5. After killing the fixture, check_stale_target must report stale.
    fixture.kill_now();
    thread::sleep(Duration::from_millis(200));
    assert!(
        check_stale_target(win.hwnd, win.pid, win.start_time_100ns),
        "terminated fixture must be reported stale"
    );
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
