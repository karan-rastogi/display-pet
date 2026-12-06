mod active_window;
mod capture;
mod classify;
mod config;
mod crypto;
mod memory;
mod ocr;
mod sensitive;

use active_window::ActiveWindowInfo;
use capture::{CapturedFrame, FrameStore};
use config::Config;
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, Manager, Runtime, State,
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
    let mut config = config::load(&app);
    config.has_consented = true;
    config::save(&app, &config)?;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_size(tauri::LogicalSize::new(160.0, 160.0));
    }
    Ok(config)
}

#[tauri::command]
fn get_active_window(app: tauri::AppHandle) -> ActiveWindowInfo {
    let config = config::load(&app);
    active_window::evaluate(&config.blacklist)
}

#[tauri::command]
fn get_blacklist(app: tauri::AppHandle) -> Vec<String> {
    config::load(&app).blacklist
}

#[tauri::command]
fn add_blacklist_entry(app: tauri::AppHandle, entry: String) -> Result<Vec<String>, String> {
    let trimmed = entry.trim().to_string();
    if trimmed.is_empty() {
        return Err("blacklist entry cannot be empty".into());
    }
    let mut config = config::load(&app);
    if !config
        .blacklist
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&trimmed))
    {
        config.blacklist.push(trimmed);
        config::save(&app, &config)?;
    }
    Ok(config.blacklist)
}

#[tauri::command]
fn remove_blacklist_entry(app: tauri::AppHandle, entry: String) -> Result<Vec<String>, String> {
    let mut config = config::load(&app);
    config
        .blacklist
        .retain(|existing| !existing.eq_ignore_ascii_case(entry.trim()));
    config::save(&app, &config)?;
    Ok(config.blacklist)
}

#[tauri::command]
fn add_current_window_to_blacklist(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let info = get_active_window(app.clone());
    if info.process_name.trim().is_empty() {
        return Err("no active window detected".into());
    }
    add_blacklist_entry(app, info.process_name)
}

#[tauri::command]
fn set_pet_window_expanded(app: tauri::AppHandle, expanded: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let size = if expanded {
        tauri::LogicalSize::new(480.0, 360.0)
    } else {
        tauri::LogicalSize::new(160.0, 160.0)
    };
    window
        .set_size(size)
        .map_err(|e| format!("unable to resize window: {e}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptureStatus {
    frames_in_memory: usize,
    latest_frame_bytes: Option<usize>,
    latest: Option<CapturedFrame>,
    interval_seconds: u64,
}

#[tauri::command]
fn get_capture_status(app: tauri::AppHandle, store: State<'_, FrameStore>) -> CaptureStatus {
    CaptureStatus {
        frames_in_memory: store.len(),
        latest_frame_bytes: store.latest_bytes().map(|bytes| bytes.len()),
        latest: store.latest_meta(),
        interval_seconds: config::load(&app).capture_interval_seconds,
    }
}

#[tauri::command]
fn set_capture_interval(app: tauri::AppHandle, seconds: u64) -> Result<u64, String> {
    let mut config = config::load(&app);
    config.capture_interval_seconds = seconds.max(1);
    config::save(&app, &config)?;
    Ok(config.capture_interval_seconds)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OcrPreview {
    available: bool,
    text: String,
    elapsed_ms: u64,
    within_target: bool,
    sensitive: bool,
}

#[tauri::command]
fn ocr_available() -> bool {
    ocr::is_available()
}

#[tauri::command]
fn ocr_latest_frame(
    app: tauri::AppHandle,
    store: State<'_, FrameStore>,
    limit_ms: Option<u64>,
) -> Result<OcrPreview, String> {
    let bytes = store
        .latest_bytes()
        .ok_or_else(|| "no frame in memory".to_string())?;
    let started = std::time::Instant::now();
    let text = ocr::process_frame(&bytes);
    let elapsed = started.elapsed();
    let target = std::time::Duration::from_millis(limit_ms.unwrap_or(capture::OCR_TARGET_MS));

    // Sensitive content must never leave the backend: discard the frame, drop
    // the text, and return an empty preview with only a boolean flag.
    if sensitive::scan(&text).is_some() {
        store.clear();
        sensitive::record_detection(&app, &chrono::Local::now().to_rfc3339());
        return Ok(OcrPreview {
            available: ocr::is_available(),
            text: String::new(),
            elapsed_ms: elapsed.as_millis() as u64,
            within_target: elapsed <= target,
            sensitive: true,
        });
    }

    Ok(OcrPreview {
        available: ocr::is_available(),
        text,
        elapsed_ms: elapsed.as_millis() as u64,
        within_target: elapsed <= target,
        sensitive: false,
    })
}

#[tauri::command]
fn memory_search(
    memory: State<'_, memory::VectorMemory>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<memory::MemoryRecord>, String> {
    memory.similar(&query, limit.unwrap_or(10).min(50))
}

#[tauri::command]
fn memory_count(memory: State<'_, memory::VectorMemory>) -> Result<i64, String> {
    memory.count()
}

#[tauri::command]
fn memory_text(memory: State<'_, memory::VectorMemory>, id: i64) -> Result<Option<String>, String> {
    memory.text_of(id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            paused: std::sync::Mutex::new(false),
        })
        .manage(FrameStore::new(10))
        .invoke_handler(tauri::generate_handler![
            get_consent,
            record_consent,
            get_active_window,
            get_blacklist,
            add_blacklist_entry,
            remove_blacklist_entry,
            add_current_window_to_blacklist,
            set_pet_window_expanded,
            get_capture_status,
            set_capture_interval,
            ocr_available,
            ocr_latest_frame,
            memory_search,
            memory_count,
            memory_text
        ])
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

            // Packaged builds ship models under the resource dir; point OCR there
            // so it resolves them instead of its dev-time fallbacks.
            if let Ok(resource_dir) = app.path().resource_dir() {
                ocr::set_model_dir(resource_dir.join("models"));
            }

            // Encrypted vector memory: AES-256 key from the OS credential store,
            // database under the app data directory.
            match app.path().app_data_dir() {
                Ok(dir) => match crypto::load_or_create_key() {
                    Ok(key) => {
                        let db_path = dir.join("memory.sqlite");
                        match memory::VectorMemory::open(&db_path, key) {
                            Ok(store) => {
                                app.manage(store);
                            }
                            Err(err) => eprintln!("vector memory unavailable: {err}"),
                        }
                    }
                    Err(err) => eprintln!("encryption key unavailable: {err}"),
                },
                Err(err) => eprintln!("app data dir unavailable: {err}"),
            }

            if let Some(window) = app.get_webview_window("main") {
                if config::load(app.handle()).has_consented {
                    let _ = window.set_size(tauri::LogicalSize::new(160.0, 160.0));
                }
                let state = capture_state(&app.state::<AppState>().paused);
                let _ = window.emit("capture-state-changed", state);
            }

            capture::spawn_capture_loop(app.handle().clone());

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
