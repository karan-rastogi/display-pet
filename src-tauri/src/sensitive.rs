//! Sensitive-content scanner for OCR text.
//!
//! The scan runs before anything is retained: a match causes the frame and the
//! recognized text to be discarded entirely. The only record kept is a single
//! log line of the form `{"event":"sensitive_detected","timestamp":"..."}` -
//! never the matched text, the digits, or the window content.

use serde::Serialize;

/// Why a text was flagged. Kept internal: it must never reach a log or the
/// frontend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensitiveKind {
    CreditCard,
    Password,
    Ssn,
    Bank,
}

const KEYWORDS: &[(&str, SensitiveKind)] = &[
    ("password", SensitiveKind::Password),
    ("ssn", SensitiveKind::Ssn),
    ("bank", SensitiveKind::Bank),
];

/// Scans OCR text for card numbers and sensitive keywords.
///
/// Card numbers require a Luhn-valid 13-19 digit run so ordinary long numbers
/// (dates, ids, version strings) do not trip the filter.
pub fn scan(text: &str) -> Option<SensitiveKind> {
    if contains_credit_card(text) {
        return Some(SensitiveKind::CreditCard);
    }

    let lowered = text.to_lowercase();
    KEYWORDS
        .iter()
        .find(|(needle, _)| lowered.contains(needle))
        .map(|(_, kind)| *kind)
}

fn contains_credit_card(text: &str) -> bool {
    let mut digits = String::new();
    let mut in_run = false;

    // The trailing newline is a non-digit, non-separator sentinel so the final
    // run is flushed before the loop ends.
    for ch in text.chars().chain(std::iter::once('\n')) {
        let is_separator = ch == ' ' || ch == '-' || ch == '.';
        if ch.is_ascii_digit() {
            digits.push(ch);
            in_run = true;
        } else if in_run && is_separator {
            // keep the run open, separators are ignored
        } else if in_run {
            if is_valid_card_run(&digits) {
                return true;
            }
            digits.clear();
            in_run = false;
        }
    }

    false
}

fn is_valid_card_run(digits: &str) -> bool {
    (13..=19).contains(&digits.len()) && luhn_valid(digits)
}

fn luhn_valid(digits: &str) -> bool {
    let mut sum = 0u32;
    let mut double = false;

    for ch in digits.chars().rev() {
        let Some(digit) = ch.to_digit(10) else {
            return false;
        };
        let mut value = digit;
        if double {
            value *= 2;
            if value > 9 {
                value -= 9;
            }
        }
        sum += value;
        double = !double;
    }

    sum % 10 == 0
}

#[derive(Serialize)]
struct SensitiveEvent<'a> {
    event: &'a str,
    timestamp: &'a str,
}

/// Builds the only record ever written for a detection: exactly two fields,
/// no matched text and no content.
pub fn event_json(timestamp: &str) -> String {
    let event = SensitiveEvent {
        event: "sensitive_detected",
        timestamp,
    };
    serde_json::to_string(&event).unwrap_or_else(|_| {
        r#"{"event":"sensitive_detected","timestamp":""}"#.to_string()
    })
}

/// Appends one detection record to `sensitive-events.log` in the app data dir
/// and mirrors it to stderr. Contains only the event name and timestamp.
pub fn record_detection<R: tauri::Runtime>(app: &tauri::AppHandle<R>, timestamp: &str) {
    let line = event_json(timestamp);
    eprintln!("{line}");

    let Ok(dir) = tauri::Manager::path(app).app_data_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("sensitive-events.log");

    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_unformatted_valid_card() {
        assert_eq!(scan("paid with 4111111111111111 today"), Some(SensitiveKind::CreditCard));
    }

    #[test]
    fn detects_space_separated_valid_card() {
        assert_eq!(
            scan("Card: 4111 1111 1111 1111"),
            Some(SensitiveKind::CreditCard)
        );
    }

    #[test]
    fn detects_dash_separated_valid_card() {
        assert_eq!(
            scan("4111-1111-1111-1111 expires soon"),
            Some(SensitiveKind::CreditCard)
        );
    }

    #[test]
    fn rejects_digits_that_fail_luhn() {
        assert_eq!(scan("order 1234567890123456 shipped"), None);
    }

    #[test]
    fn rejects_short_numbers() {
        assert_eq!(scan("2026-12-06 12:30:45 build 12345"), None);
    }

    #[test]
    fn detects_password_keyword_case_insensitively() {
        assert_eq!(scan("Enter Password:"), Some(SensitiveKind::Password));
        assert_eq!(scan("PASSWORD RESET"), Some(SensitiveKind::Password));
    }

    #[test]
    fn detects_ssn_keyword() {
        assert_eq!(scan("my ssn is on file"), Some(SensitiveKind::Ssn));
        assert_eq!(scan("SSN"), Some(SensitiveKind::Ssn));
    }

    #[test]
    fn detects_bank_keyword() {
        assert_eq!(scan("Bank Account details"), Some(SensitiveKind::Bank));
        assert_eq!(scan("online banking"), Some(SensitiveKind::Bank));
    }

    #[test]
    fn passes_ordinary_text() {
        assert_eq!(scan("Hello Display Pet\nProductivity Report 2026"), None);
        assert_eq!(scan(""), None);
    }

    #[test]
    fn luhn_accepts_known_valid_numbers() {
        assert!(luhn_valid("4111111111111111"));
        assert!(luhn_valid("5500005555555559"));
        assert!(luhn_valid("378282246310005"));
    }

    #[test]
    fn luhn_rejects_invalid_numbers() {
        assert!(!luhn_valid("4111111111111112"));
        assert!(!luhn_valid("1234567890123456"));
    }

    #[test]
    fn event_json_has_only_event_and_timestamp() {
        let json = event_json("2026-12-06T10:00:00+00:00");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 2, "log record must have exactly two fields");
        assert_eq!(object.get("event").unwrap(), "sensitive_detected");
        assert_eq!(
            object.get("timestamp").unwrap(),
            "2026-12-06T10:00:00+00:00"
        );
    }

    #[test]
    fn event_json_never_contains_scanned_content() {
        let text = "Card 4111 1111 1111 1111 password hunter2";
        assert!(scan(text).is_some());
        let json = event_json("2026-12-06T10:00:00+00:00");
        assert!(!json.contains("4111"));
        assert!(!json.contains("hunter2"));
        assert!(!json.to_lowercase().contains("password"));
    }

    #[test]
    fn event_json_exact_shape() {
        assert_eq!(
            event_json("2026-12-06T10:00:00+00:00"),
            r#"{"event":"sensitive_detected","timestamp":"2026-12-06T10:00:00+00:00"}"#
        );
    }
}
