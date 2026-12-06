//! Maps the foreground window (title + process) to a coarse activity category.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Ide,
    Terminal,
    Browser,
    Chat,
    Email,
    Office,
    Media,
    Meeting,
    Other,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Ide => "ide",
            Category::Terminal => "terminal",
            Category::Browser => "browser",
            Category::Chat => "chat",
            Category::Email => "email",
            Category::Office => "office",
            Category::Media => "media",
            Category::Meeting => "meeting",
            Category::Other => "other",
        }
    }
}

const PROCESS_RULES: &[(&str, Category)] = &[
    ("code.exe", Category::Ide),
    ("code - insiders.exe", Category::Ide),
    ("cursor.exe", Category::Ide),
    ("devenv.exe", Category::Ide),
    ("idea64.exe", Category::Ide),
    ("pycharm64.exe", Category::Ide),
    ("webstorm64.exe", Category::Ide),
    ("goland64.exe", Category::Ide),
    ("clion64.exe", Category::Ide),
    ("rider64.exe", Category::Ide),
    ("android studio.exe", Category::Ide),
    ("sublime_text.exe", Category::Ide),
    ("vim", Category::Ide),
    ("nvim", Category::Ide),
    ("emacs", Category::Ide),
    ("xcode", Category::Ide),
    ("windowsterminal.exe", Category::Terminal),
    ("wt.exe", Category::Terminal),
    ("powershell.exe", Category::Terminal),
    ("pwsh.exe", Category::Terminal),
    ("cmd.exe", Category::Terminal),
    ("conhost.exe", Category::Terminal),
    ("bash", Category::Terminal),
    ("zsh", Category::Terminal),
    ("alacritty", Category::Terminal),
    ("wezterm-gui.exe", Category::Terminal),
    ("chrome.exe", Category::Browser),
    ("msedge.exe", Category::Browser),
    ("firefox.exe", Category::Browser),
    ("brave.exe", Category::Browser),
    ("opera.exe", Category::Browser),
    ("vivaldi.exe", Category::Browser),
    ("safari", Category::Browser),
    ("slack.exe", Category::Chat),
    ("discord.exe", Category::Chat),
    ("teams.exe", Category::Chat),
    ("ms-teams.exe", Category::Chat),
    ("telegram.exe", Category::Chat),
    ("whatsapp.exe", Category::Chat),
    ("signal.exe", Category::Chat),
    ("zoom.exe", Category::Meeting),
    ("outlook.exe", Category::Email),
    ("thunderbird.exe", Category::Email),
    ("winword.exe", Category::Office),
    ("excel.exe", Category::Office),
    ("powerpnt.exe", Category::Office),
    ("onenote.exe", Category::Office),
    ("notion.exe", Category::Office),
    ("soffice.bin", Category::Office),
    ("spotify.exe", Category::Media),
    ("vlc.exe", Category::Media),
    ("mpv.exe", Category::Media),
];

const CHAT_HOSTS: &[&str] = &[
    "discord", "slack", "teams", "whatsapp", "telegram", "messenger", "web.whatsapp",
];
const EMAIL_HOSTS: &[&str] = &["mail.google", "outlook.live", "outlook.office", "gmail"];
const MEETING_HOSTS: &[&str] = &["meet.google", "zoom.us", "teams.microsoft"];

fn process_category(process: &str) -> Option<Category> {
    let lowered = process.to_lowercase();
    PROCESS_RULES
        .iter()
        .find(|(needle, _)| lowered == *needle || lowered.ends_with(needle))
        .map(|(_, category)| *category)
}

/// Classifies a window from its title and process name.
///
/// Process rules win; for browsers and unknown processes the window title is
/// used to spot chat, mail, and meeting sites so a browser tab is not always
/// reported as plain browsing.
pub fn classify(title: &str, process: &str) -> Category {
    if let Some(category) = process_category(process) {
        if category == Category::Browser || category == Category::Ide || category == Category::Terminal {
            return refine_by_title(title, category);
        }
        return category;
    }
    refine_by_title(title, Category::Other)
}

fn refine_by_title(title: &str, fallback: Category) -> Category {
    let lowered = title.to_lowercase();
    if CHAT_HOSTS.iter().any(|host| lowered.contains(host)) {
        return Category::Chat;
    }
    if MEETING_HOSTS.iter().any(|host| lowered.contains(host)) {
        return Category::Meeting;
    }
    if EMAIL_HOSTS.iter().any(|host| lowered.contains(host)) {
        return Category::Email;
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ides() {
        assert_eq!(classify("main.rs - display-pet - Visual Studio Code", "Code.exe"), Category::Ide);
        assert_eq!(classify("project - Cursor", "Cursor.exe"), Category::Ide);
    }

    #[test]
    fn classifies_terminals() {
        assert_eq!(classify("PowerShell", "powershell.exe"), Category::Terminal);
        assert_eq!(classify("bash", "bash"), Category::Terminal);
    }

    #[test]
    fn classifies_plain_browser() {
        assert_eq!(
            classify("Rust documentation - Google Chrome", "chrome.exe"),
            Category::Browser
        );
    }

    #[test]
    fn browser_title_refines_to_chat() {
        assert_eq!(
            classify("Discord | general - Google Chrome", "chrome.exe"),
            Category::Chat
        );
    }

    #[test]
    fn browser_title_refines_to_email() {
        assert_eq!(
            classify("Inbox - mail.google.com - Firefox", "firefox.exe"),
            Category::Email
        );
    }

    #[test]
    fn classifies_native_chat_and_meeting() {
        assert_eq!(classify("Slack", "slack.exe"), Category::Chat);
        assert_eq!(classify("Zoom Meeting", "zoom.exe"), Category::Meeting);
    }

    #[test]
    fn classifies_office_and_media() {
        assert_eq!(classify("report.docx - Word", "WINWORD.EXE"), Category::Office);
        assert_eq!(classify("Spotify", "spotify.exe"), Category::Media);
    }

    #[test]
    fn unknown_process_is_other() {
        assert_eq!(classify("Some App", "someapp.exe"), Category::Other);
    }

    #[test]
    fn category_strings_are_stable() {
        assert_eq!(Category::Ide.as_str(), "ide");
        assert_eq!(Category::Chat.as_str(), "chat");
        assert_eq!(Category::Other.as_str(), "other");
    }
}
