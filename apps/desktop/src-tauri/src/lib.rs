//! HellDive Tauri v2 desktop shell entry point.

mod brain_log;
mod commands;
pub mod dpi;
mod readiness;
mod runtime;
mod voice;
mod win32_windows;

use commands::DesktopState;
use tauri::{
    Manager, RunEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

#[cfg(windows)]
fn start_global_hooks(app: &tauri::AppHandle) {
    use std::future::Future;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::task::{Context, Poll, Waker};
    use std::thread;
    use std::time::Duration;

    use helldive_protocol::traits::{HookBackend, HookEvent};
    use helldive_win_backend::{HookConfig, Win32HookBackend};
    use serde_json::json;
    use tauri::Emitter;

    fn poll_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("Win32HookBackend::poll_event must be immediately ready"),
        }
    }

    let state = app.state::<DesktopState>();
    match Win32HookBackend::start(HookConfig::default()) {
        Ok(backend) => {
            let backend = Arc::new(backend);
            state.hook_active.store(true, Ordering::Release);
            if let Ok(mut slot) = state.hook_backend.lock() {
                *slot = Some(Arc::clone(&backend));
            }
            state.log_event("INFO", "hooks_started", "WH_KEYBOARD_LL+WH_MOUSE_LL active");

            let app_handle = app.clone();
            let stop_flag = Arc::clone(&state.hook_stop);
            let _ = thread::Builder::new()
                .name("helldive-hook-poller".to_owned())
                .spawn(move || {
                    while !stop_flag.load(Ordering::Acquire) {
                        match poll_ready(backend.poll_event()) {
                            Ok(Some(event)) => {
                                let is_fatal = matches!(event, HookEvent::HookFailed { .. });
                                let st = app_handle.state::<DesktopState>();
                                match event {
                                    HookEvent::PttPressed => st.voice.on_ptt_press(&app_handle),
                                    HookEvent::PttReleased => st.voice.on_ptt_release(&app_handle),
                                    _ => {}
                                }
                                let (should_stop, payload) = st.handle_hook_event(&event);
                                let _ = app_handle.emit("helldive://hook-event", payload);
                                if should_stop {
                                    let _ = app_handle.emit("helldive://stopped", json!({}));
                                }
                                if is_fatal {
                                    break;
                                }
                            }
                            Ok(None) => thread::sleep(Duration::from_millis(25)),
                            Err(err) => {
                                let st = app_handle.state::<DesktopState>();
                                let (should_stop, payload) =
                                    st.handle_hook_event(&HookEvent::HookFailed {
                                        message: err.to_string(),
                                    });
                                let _ = app_handle.emit("helldive://hook-event", payload);
                                if should_stop {
                                    let _ = app_handle.emit("helldive://stopped", json!({}));
                                }
                                break;
                            }
                        }
                    }
                });
        }
        Err(err) => {
            let msg = state.redactor.scrub_for_storage(&err.to_string());
            state.hook_active.store(false, Ordering::Release);
            if let Ok(mut slot) = state.hook_error.lock() {
                *slot = Some(msg.clone());
            }
            state.log_event("WARN", "hooks_start_failed", &msg);
        }
    }
}

#[cfg(not(windows))]
fn start_global_hooks(_app: &tauri::AppHandle) {}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = helldive_win_backend::enable_per_monitor_dpi_v2();
    let display_watcher_slot: std::sync::Arc<
        std::sync::Mutex<Option<helldive_win_backend::DisplayChangeWatcher>>,
    > = std::sync::Arc::new(std::sync::Mutex::new(None));
    #[cfg(windows)]
    let watcher_setup_slot = std::sync::Arc::clone(&display_watcher_slot);
    let app = tauri::Builder::default()
        .manage(DesktopState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(popover) = app.get_webview_window("popover") {
                let _ = popover.show();
                let _ = popover.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let state = app.state::<DesktopState>();
            state.runtime.attach_app(app.handle().clone());
            state.persist_readiness();
            state.log_event(
                "INFO",
                "app_started",
                &format!("version={}", env!("CARGO_PKG_VERSION")),
            );

            // Apply WDA_EXCLUDEFROMCAPTURE to every HellDive window so screen
            // capture never sees our own UI or confirmation pill.
            for label in ["popover", "onboarding", "settings", "overlay", "confirm"] {
                if let Some(win) = app.get_webview_window(label) {
                    win32_windows::apply_capture_exclusion(&win, true);
                }
            }
            if let Some(overlay) = app.get_webview_window("overlay") {
                win32_windows::size_overlay_to_virtual_screen(&overlay);
                win32_windows::configure_overlay_styles(&overlay, true);
            }
            if let Some(confirm) = app.get_webview_window("confirm") {
                win32_windows::configure_no_activate(&confirm);
            }

            // Start low-level Escx2 / PTT hooks gracefully (never crash if denied).
            start_global_hooks(app.handle());

            // Refresh overlay virtual-screen bounds automatically on WM_DISPLAYCHANGE.
            #[cfg(windows)]
            {
                let handle = app.handle().clone();
                if let Ok(watcher) = helldive_win_backend::DisplayChangeWatcher::start(Some(
                    std::sync::Arc::new(move || {
                        let handle_ui = handle.clone();
                        let _ = handle.run_on_main_thread(move || {
                            if let Some(overlay) = handle_ui.get_webview_window("overlay") {
                                win32_windows::size_overlay_to_virtual_screen(&overlay);
                            }
                        });
                    }),
                )) && let Ok(mut slot) = watcher_setup_slot.lock()
                {
                    *slot = Some(watcher);
                }
            }

            // System tray menu
            let open_item = MenuItem::with_id(app, "open", "Open HellDive", true, None::<&str>)?;
            let settings_item =
                MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let onboarding_item =
                MenuItem::with_id(app, "onboarding", "Setup Wizard…", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit HellDive", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&open_item, &settings_item, &onboarding_item, &quit_item],
            )?;

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("HellDive — Ready (Esc×2 stops everything)")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(w) = app.get_webview_window("popover") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "settings" => {
                        if let Some(w) = app.get_webview_window("settings") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "onboarding" => {
                        if let Some(w) = app.get_webview_window("onboarding") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("popover") {
                            if w.is_visible().unwrap_or(false) {
                                let _ = w.hide();
                            } else {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            tray.build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::list_windows,
            commands::submit_task,
            commands::stop_active_task,
            commands::set_mode,
            commands::set_target_app,
            commands::set_live_mode,
            commands::update_settings,
            commands::save_api_key,
            commands::delete_api_key,
            commands::reply_confirm,
            commands::open_window,
            commands::hide_window,
            commands::set_overlay_interactive,
            commands::refresh_overlay_layout,
            commands::set_popover_bounds,
            commands::drag_popover_dot,
            commands::clear_drawings,
            commands::install_speech_model,
            commands::remove_speech_model,
            commands::add_app_note,
            commands::remove_app_note,
            commands::check_for_updates,
            commands::install_update,
            commands::copy_diagnostic_report,
        ])
        .build(tauri::generate_context!())
        .expect("error while building HellDive desktop");

    app.run(move |handle, event| {
        if matches!(event, RunEvent::Exit) {
            if let Ok(mut w) = display_watcher_slot.lock() {
                w.take();
            }
            let state = handle.state::<DesktopState>();
            state.voice.stop_all();
            state.runtime.cancel_active();
            state
                .hook_stop
                .store(true, std::sync::atomic::Ordering::Release);
            let _ = state.release_held_inputs();
            #[cfg(windows)]
            if let Ok(mut slot) = state.hook_backend.lock() {
                slot.take();
            }
        }
    });
}
