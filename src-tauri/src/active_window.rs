use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWindowInfo {
    pub title: String,
    pub app_name: String,
    pub process_name: String,
    pub status: WindowStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowStatus {
    Allowed,
    Blocked,
}

pub fn process_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Case-insensitive match of the blacklist entry against title, app name, or
/// process name. Entries may be a bare name or a normalized process name.
pub fn matches_blacklist(title: &str, process: &str, app_name: &str, blacklist: &[String]) -> bool {
    let haystacks = [title, process, app_name];
    blacklist.iter().any(|entry| {
        let needle = entry.trim().to_lowercase();
        !needle.is_empty()
            && haystacks
                .iter()
                .any(|hay| hay.to_lowercase().contains(&needle))
    })
}

pub fn evaluate(blacklist: &[String]) -> ActiveWindowInfo {
    match active_win_pos_rs::get_active_window() {
        Ok(window) => {
            let process = process_name(&window.process_path);
            let blocked = matches_blacklist(
                &window.title,
                &process,
                &window.app_name,
                blacklist,
            );
            ActiveWindowInfo {
                title: window.title,
                app_name: window.app_name,
                process_name: process,
                status: if blocked {
                    WindowStatus::Blocked
                } else {
                    WindowStatus::Allowed
                },
            }
        }
        Err(()) => ActiveWindowInfo {
            title: String::new(),
            app_name: String::new(),
            process_name: String::new(),
            status: WindowStatus::Allowed,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| entry.to_string()).collect()
    }

    #[test]
    fn matches_process_name_case_insensitively() {
        let blacklist = list(&["chrome.exe"]);
        assert!(matches_blacklist(
            "New Tab",
            "Chrome.EXE",
            "Google Chrome",
            &blacklist
        ));
    }

    #[test]
    fn matches_window_title_substring() {
        let blacklist = list(&["youtube"]);
        assert!(matches_blacklist(
            "YouTube - Google Chrome",
            "chrome.exe",
            "Google Chrome",
            &blacklist
        ));
    }

    #[test]
    fn matches_app_name() {
        let blacklist = list(&["Google Chrome"]);
        assert!(matches_blacklist(
            "Some Title",
            "chrome.exe",
            "Google Chrome",
            &blacklist
        ));
    }

    #[test]
    fn ignores_unrelated_windows() {
        let blacklist = list(&["chrome.exe", "youtube"]);
        assert!(!matches_blacklist(
            "main.rs - display-pet - Visual Studio Code",
            "Code.exe",
            "Visual Studio Code",
            &blacklist
        ));
    }

    #[test]
    fn ignores_blank_entries() {
        let blacklist = list(&["", "   "]);
        assert!(!matches_blacklist("Any", "any.exe", "Any", &blacklist));
    }

    #[test]
    fn empty_blacklist_allows_everything() {
        assert!(!matches_blacklist("Any", "any.exe", "Any", &[]));
    }
}

