use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub has_consented: bool,
    #[serde(default)]
    pub blacklist: Vec<String>,
    #[serde(default = "default_capture_interval")]
    pub capture_interval_seconds: u64,
}

fn default_capture_interval() -> u64 {
    5
}

fn config_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("unable to resolve app data dir: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("unable to create app data dir: {e}"))?;
    Ok(dir.join("config.json"))
}

pub fn load<R: Runtime>(app: &AppHandle<R>) -> Config {
    let Ok(path) = config_path(app) else {
        return Config::default();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Config::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save<R: Runtime>(app: &AppHandle<R>, config: &Config) -> Result<(), String> {
    let path = config_path(app)?;
    let json =
        serde_json::to_string_pretty(config).map_err(|e| format!("unable to encode config: {e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("unable to write config: {e}"))
}
