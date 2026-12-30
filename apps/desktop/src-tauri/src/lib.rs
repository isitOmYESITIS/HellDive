//! HellDive Tauri v2 desktop shell entry point.

mod brain_log;
mod commands;
pub mod dpi;
mod readiness;
mod win32_windows;

use commands::DesktopState;
use tauri::{
    Manager,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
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
        .setup(|app| {
            app.state::<DesktopState>().persist_readiness();
            app.state::<DesktopState>().log_event(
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
                win32_windows::configure_overlay_styles(&overlay, true);
            }
            if let Some(confirm) = app.get_webview_window("confirm") {
                win32_windows::configure_no_activate(&confirm);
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
            commands::set_overlay_interactive,
            commands::set_popover_bounds,
            commands::drag_popover_dot,
            commands::clear_drawings,
            commands::install_speech_model,
            commands::remove_speech_model,
            commands::copy_diagnostic_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HellDive desktop");
}
