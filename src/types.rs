use serde::{Deserialize, Serialize};

/// Truncate a string to `max_chars` characters, appending "..." if truncated.
pub fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() > max_chars {
        let t: String = s.chars().take(max_chars).collect();
        format!("{t}...")
    } else {
        s.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawMessage {
    pub content: String,
    pub session_id: String,
    pub project: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedMessage {
    pub raw: RawMessage,
    pub normalized: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cluster {
    pub id: usize,
    pub representative: String,
    pub sample_raw: String,
    pub sample_raws: Vec<String>,
    pub messages: Vec<NormalizedMessage>,
    pub frequency: usize,
    pub project_count: usize,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub rank: usize,
    pub suggested_name: String,
    pub description: String,
    pub cluster: Cluster,
    pub existing_match: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScanCache {
    pub scanned_at: String,
    pub total_sessions: usize,
    pub total_messages: usize,
    pub clusters: Vec<Cluster>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExistingSkill {
    pub name: String,
    pub description: String,
    pub trigger_phrases: Vec<String>,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_string() {
        assert_eq!(truncate("hello", 10), "hello");
    }

    #[test]
    fn truncate_long_string() {
        assert_eq!(truncate("hello world", 5), "hello...");
    }

    #[test]
    fn truncate_exact_boundary() {
        assert_eq!(truncate("hello", 5), "hello");
    }

    #[test]
    fn truncate_unicode_safe() {
        assert_eq!(truncate("café résumé", 4), "café...");
    }
}
