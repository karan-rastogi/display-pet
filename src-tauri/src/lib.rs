mod config;

use config::Config;
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, Manager, Runtime,
};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureState {
    Active,
    Paused,
}

struct AppState {
    paused: std::sync::Mutex<bool>,
}

fn capture_state(paused: &std::sync::Mutex<bool>) -> CaptureState {
    if *paused.lock().unwrap() {
        CaptureState::Paused
    } else {
        CaptureState::Active
    }
}

fn set_capture_state<R: Runtime>(app: &tauri::AppHandle<R>, paused: bool) {
    let state = app.state::<AppState>();
    {
        let mut guard = state.paused.lock().unwrap();
        *guard = paused;
    }
    let next = if paused {
        CaptureState::Paused
    } else {
        CaptureState::Active
    };
    let _ = app.emit("capture-state-changed", next);
}

#[tauri::command]
fn get_consent(app: tauri::AppHandle) -> Config {
    config::load(&app)
}

#[tauri::command]
fn record_consent(app: tauri::AppHandle) -> Result<Config, String> {
    let config = Config {
        has_consented: true,
    };
    config::save(&app, &config)?;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_size(tauri::LogicalSize::new(160.0, 160.0));
    }
    Ok(config)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            paused: std::sync::Mutex::new(false),
        })
        .invoke_handler(tauri::generate_handler![get_consent, record_consent])
        .setup(|app| {
            let pause = MenuItem::with_id(app, "pause", "Pause Capture", true, None::<&str>)?;
            let resume = MenuItem::with_id(app, "resume", "Resume Capture", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&pause, &resume, &quit])?;

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Display Pet")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "pause" => set_capture_state(app, true),
                    "resume" => set_capture_state(app, false),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click { .. } = event {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            if let Some(window) = app.get_webview_window("main") {
                if config::load(app.handle()).has_consented {
                    let _ = window.set_size(tauri::LogicalSize::new(160.0, 160.0));
                }
                let state = capture_state(&app.state::<AppState>().paused);
                let _ = window.emit("capture-state-changed", state);
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
