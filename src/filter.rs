use std::sync::OnceLock;

use regex::Regex;

use crate::types::{NormalizedMessage, RawMessage};

const SYSTEM_PREFIXES: &[&str] = &[
    "<command-name>",
    "<command-message>",
    "<local-command",
    "<system_instruction>",
    "<system-reminder>",
    "<task-notification>",
    "<teammate-message",
    "Stop hook feedback:",
    "[{\"type\":\"tool_result\"",
    "[{'type': 'tool_result'",
    "[{\"type\":\"text\"",
    "[{'type': 'text'",
];

const MIN_LENGTH: usize = 10;
const MAX_LENGTH: usize = 500;

struct NormalizeRegexes {
    url: Regex,
    path: Regex,
    home: Regex,
    num: Regex,
    uuid: Regex,
    ws: Regex,
}

fn regexes() -> &'static NormalizeRegexes {
    static REGEXES: OnceLock<NormalizeRegexes> = OnceLock::new();
    REGEXES.get_or_init(|| NormalizeRegexes {
        url: Regex::new(r"https?://\S+").expect("valid regex"),
        path: Regex::new(r"(?:/[a-zA-Z0-9._-]+){2,}").expect("valid regex"),
        home: Regex::new(r"~/\S+").expect("valid regex"),
        num: Regex::new(r"#\d+").expect("valid regex"),
        uuid: Regex::new(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
            .expect("valid regex"),
        ws: Regex::new(r"\s+").expect("valid regex"),
    })
}

pub fn is_system_message(content: &str) -> bool {
    let trimmed = content.trim();
    SYSTEM_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

pub fn filter_message(msg: &RawMessage) -> bool {
    let content = msg.content.trim();
    let char_count = content.chars().count();
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&char_count) {
        return false;
    }
    if is_system_message(content) {
        return false;
    }
    // Skip continuation/resume messages
    if content.contains("This session is being continued from a previous conversation") {
        return false;
    }
    true
}

pub fn normalize(content: &str) -> String {
    let re = regexes();
    let lowered = content.to_lowercase().trim().to_string();

    let result = re.url.replace_all(&lowered, "<URL>").to_string();
    let result = re.home.replace_all(&result, "<PATH>").to_string();
    let result = re.path.replace_all(&result, "<PATH>").to_string();
    let result = re.num.replace_all(&result, "<NUM>").to_string();
    let result = re.uuid.replace_all(&result, "<UUID>").to_string();
    re.ws.replace_all(&result, " ").trim().to_string()
}

pub fn filter_and_normalize(messages: Vec<RawMessage>) -> Vec<NormalizedMessage> {
    messages
        .into_iter()
        .filter(filter_message)
        .map(|m| {
            let normalized = normalize(&m.content);
            NormalizedMessage { raw: m, normalized }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(content: &str) -> RawMessage {
        RawMessage {
            content: content.to_string(),
            session_id: "test".to_string(),
            project: "test".to_string(),
            timestamp: String::new(),
        }
    }

    // --- normalize ---

    #[test]
    fn normalize_replaces_urls() {
        assert_eq!(
            normalize("check https://example.com/foo please"),
            "check <URL> please"
        );
    }

    #[test]
    fn normalize_replaces_file_paths() {
        assert_eq!(normalize("edit /src/main.rs"), "edit <PATH>");
    }

    #[test]
    fn normalize_replaces_home_paths() {
        assert_eq!(normalize("read ~/Documents/foo.txt"), "read <PATH>");
    }

    #[test]
    fn normalize_replaces_issue_numbers() {
        assert_eq!(normalize("fix #123 and #456"), "fix <NUM> and <NUM>");
    }

    #[test]
    fn normalize_replaces_uuids() {
        assert_eq!(
            normalize("session a1b2c3d4-e5f6-7890-abcd-ef1234567890 done"),
            "session <UUID> done"
        );
    }

    #[test]
    fn normalize_collapses_whitespace() {
        assert_eq!(normalize("hello   world\t\nfoo"), "hello world foo");
    }

    #[test]
    fn normalize_lowercases() {
        assert_eq!(normalize("Commit And PUSH"), "commit and push");
    }

    #[test]
    fn normalize_mixed_content() {
        let input = "Fix #42 in https://github.com/foo/bar at /src/lib.rs";
        let result = normalize(input);
        assert_eq!(result, "fix <NUM> in <URL> at <PATH>");
    }

    #[test]
    fn normalize_empty_string() {
        assert_eq!(normalize(""), "");
    }

    // --- is_system_message ---

    #[test]
    fn detects_system_prefixes() {
        assert!(is_system_message("<command-name>foo</command-name>"));
        assert!(is_system_message("<system-reminder>blah"));
        assert!(is_system_message("<task-notification>something"));
        assert!(is_system_message("[{\"type\":\"tool_result\""));
    }

    #[test]
    fn normal_messages_not_system() {
        assert!(!is_system_message("commit & push"));
        assert!(!is_system_message("fix the bug in parser"));
    }

    // --- filter_message ---

    #[test]
    fn rejects_too_short() {
        assert!(!filter_message(&raw("short")));
    }

    #[test]
    fn rejects_too_long() {
        let long = "a".repeat(501);
        assert!(!filter_message(&raw(&long)));
    }

    #[test]
    fn accepts_boundary_lengths() {
        let min = "a".repeat(10);
        assert!(filter_message(&raw(&min)));

        let max = "a".repeat(500);
        assert!(filter_message(&raw(&max)));
    }

    #[test]
    fn rejects_system_messages() {
        assert!(!filter_message(&raw("<system-reminder>some content here")));
    }

    #[test]
    fn rejects_continuation_messages() {
        assert!(!filter_message(&raw(
            "This session is being continued from a previous conversation that ran out"
        )));
    }

    #[test]
    fn accepts_valid_user_message() {
        assert!(filter_message(&raw("commit & push to main")));
    }

    #[test]
    fn char_count_not_byte_count() {
        // 10 chars with accents (each é is 2 bytes, so 11 bytes but 10 chars)
        let msg = "éééééééééé";
        assert_eq!(msg.chars().count(), 10);
        assert!(filter_message(&raw(msg)));
    }

    // --- filter_and_normalize ---

    #[test]
    fn pipeline_filters_and_normalizes() {
        let messages = vec![
            raw("short"),
            raw("commit and push to main branch"),
            raw("<system-reminder>ignored"),
        ];
        let result = filter_and_normalize(messages);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].normalized, "commit and push to main branch");
    }
}
