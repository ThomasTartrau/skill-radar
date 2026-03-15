use std::fs;
use std::path::Path;

use std::collections::HashSet;

use crate::types::{Cluster, ExistingSkill};

/// Minimum combined score to consider a cluster as matching an existing skill.
/// Tuned to catch real overlaps (e.g. "cargo fmt && clippy" vs /lint-check)
/// while avoiding false positives on short/vague descriptions.
const MATCH_THRESHOLD: f64 = 0.28;

/// Weights for the multi-signal scoring formula.
const WEIGHT_KEYWORD: f64 = 0.3;
const WEIGHT_DESCRIPTION: f64 = 0.3;
const WEIGHT_TRIGGER: f64 = 0.4;

/// A single strong signal (>0.4) is enough to match on its own,
/// scaled by this factor to produce the combined score.
const SINGLE_SIGNAL_FACTOR: f64 = 0.7;

/// Minimum number of meaningful words in a skill description
/// for the description Jaccard signal to be used.
/// Avoids false positives on trivially short descriptions like "Do it".
const MIN_DESC_WORDS: usize = 3;

/// Word set with punctuation stripped from each word (for better matching)
fn clean_word_set(s: &str) -> HashSet<String> {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let intersection = a.iter().filter(|w| b.contains(*w)).count() as f64;
    let union = (a.len() + b.len()) as f64 - intersection;
    if union == 0.0 {
        return 0.0;
    }
    intersection / union
}

pub fn discover_existing_skills(claude_dir: &Path) -> Vec<ExistingSkill> {
    let mut skills = Vec::new();

    // Scan ~/.claude/skills/*/SKILL.md
    let skills_dir = claude_dir.join("skills");
    if skills_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&skills_dir) {
            for entry in entries.flatten() {
                let skill_md = entry.path().join("SKILL.md");
                if skill_md.exists() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let content = fs::read_to_string(&skill_md).unwrap_or_default();
                    let description = extract_description_from_content(&content);
                    let trigger_phrases = extract_triggers_from_content(&content);
                    skills.push(ExistingSkill {
                        name,
                        description,
                        trigger_phrases,
                        path: skill_md.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }

    // Scan ~/.claude/commands/*.md
    let commands_dir = claude_dir.join("commands");
    if commands_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&commands_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("md") {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("unknown")
                        .to_string();
                    let description = fs::read_to_string(&path)
                        .unwrap_or_default()
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string();
                    skills.push(ExistingSkill {
                        name,
                        description,
                        trigger_phrases: Vec::new(),
                        path: path.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }

    skills
}

fn extract_description_from_content(content: &str) -> String {
    // Parse YAML frontmatter for description
    if let Some(rest) = content.strip_prefix("---") {
        let end = rest.find("---");
        if let Some(end_idx) = end {
            let frontmatter = &rest[..end_idx];
            for line in frontmatter.lines() {
                let trimmed = line.trim();
                if let Some(value) = trimmed.strip_prefix("description:") {
                    return value
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                }
            }
        }
    }

    // Fallback: first non-empty, non-frontmatter line
    content
        .lines()
        .find(|l| !l.trim().is_empty() && !l.starts_with("---") && !l.starts_with('#'))
        .unwrap_or("")
        .to_string()
}

/// Extract trigger phrases from SKILL.md content.
/// Looks for quoted strings and bullet-list items under trigger/example sections.
fn extract_triggers_from_content(content: &str) -> Vec<String> {
    let mut phrases = Vec::new();
    let content_lower = content.to_lowercase();

    // Extract quoted phrases (double and single quotes) that look like trigger phrases
    for (quote_char, alt_quote) in [('"', '\''), ('\'', '"')] {
        let chars: Vec<char> = content_lower.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == quote_char {
                let start = i + 1;
                i += 1;
                while i < chars.len() && chars[i] != quote_char {
                    i += 1;
                }
                if i < chars.len() {
                    let phrase: String = chars[start..i].iter().collect();
                    let trimmed = phrase.trim();
                    // Keep phrases that look like user commands (5-80 chars, no code-like content)
                    if trimmed.len() >= 5
                        && trimmed.len() <= 80
                        && !trimmed.contains('{')
                        && !trimmed.contains('}')
                        && !trimmed.contains('(')
                        && !trimmed.starts_with("http")
                        && !trimmed.starts_with('/')
                        && !trimmed.contains(alt_quote)
                    {
                        phrases.push(trimmed.to_string());
                    }
                }
            }
            i += 1;
        }
    }

    // Extract bullet-list items under trigger/example/when sections
    let mut in_trigger_section = false;
    for line in content_lower.lines() {
        let trimmed = line.trim();

        // Detect section headers related to triggers
        if trimmed.starts_with('#')
            || trimmed.starts_with("trigger")
            || trimmed.starts_with("example")
            || trimmed.starts_with("when to")
            || trimmed.starts_with("also trigger")
            || trimmed.starts_with("use when")
            || trimmed.starts_with("use this")
        {
            in_trigger_section = trimmed.contains("trigger")
                || trimmed.contains("example")
                || trimmed.contains("when to")
                || trimmed.contains("use when")
                || trimmed.contains("use this");
            continue;
        }

        // Empty line ends trigger section
        if trimmed.is_empty() {
            in_trigger_section = false;
            continue;
        }

        if in_trigger_section {
            if let Some(bullet_content) = trimmed.strip_prefix("- ") {
                let clean = bullet_content.trim_matches('"').trim_matches('\'').trim();
                if clean.len() >= 5 && clean.len() <= 80 {
                    phrases.push(clean.to_string());
                }
            }
        }
    }

    // Deduplicate
    phrases.sort();
    phrases.dedup();
    phrases
}

/// Multi-signal matching: name keywords + description similarity + trigger phrase matching.
/// Returns the matched skill name if confidence is high enough.
pub fn find_existing_match(cluster: &Cluster, skills: &[ExistingSkill]) -> Option<String> {
    let repr_lower = cluster.representative.to_lowercase();
    let repr_words = clean_word_set(&repr_lower);

    // Also build word sets from sample_raws for broader matching
    let sample_data: Vec<_> = cluster
        .sample_raws
        .iter()
        .map(|s| {
            let lower = s.to_lowercase();
            let ws = clean_word_set(&lower);
            (lower, ws)
        })
        .collect();

    // Combined word set from representative + all samples
    let all_words: HashSet<String> = repr_words
        .iter()
        .chain(sample_data.iter().flat_map(|(_, ws)| ws.iter()))
        .cloned()
        .collect();

    let mut best: Option<(String, f64)> = None;

    for skill in skills {
        let name_lower = skill.name.to_lowercase();

        // Signal 1: Skill name keyword matching (check against representative AND samples)
        let name_parts: Vec<&str> = name_lower.split('-').collect();
        let meaningful_parts: Vec<&&str> = name_parts.iter().filter(|p| p.len() > 3).collect();
        let keyword_hits = meaningful_parts
            .iter()
            .filter(|part| all_words.iter().any(|w| w == **part))
            .count();
        let keyword_ratio = if !meaningful_parts.is_empty() {
            keyword_hits as f64 / meaningful_parts.len() as f64
        } else {
            0.0
        };

        // Signal 2: Description Jaccard similarity (with punctuation-clean words)
        // Only use description signal if the description is meaningful enough
        let desc_words = clean_word_set(&skill.description);
        let desc_jaccard = if desc_words.len() > MIN_DESC_WORDS {
            let desc_jaccard_repr = jaccard(&repr_words, &desc_words);
            let desc_jaccard_samples = sample_data
                .iter()
                .map(|(_, ws)| jaccard(ws, &desc_words))
                .fold(0.0_f64, f64::max);
            desc_jaccard_repr.max(desc_jaccard_samples)
        } else {
            0.0
        };

        // Signal 3: Trigger phrase matching
        let trigger_ratio = if skill.trigger_phrases.is_empty() {
            0.0
        } else {
            let all_text: Vec<&str> = std::iter::once(repr_lower.as_str())
                .chain(sample_data.iter().map(|(s, _)| s.as_str()))
                .collect();

            let matched = skill
                .trigger_phrases
                .iter()
                .filter(|trigger| all_text.iter().any(|text| text.contains(trigger.as_str())))
                .count();
            matched as f64 / skill.trigger_phrases.len() as f64
        };

        // Combined score: weighted sum, but also allow a single strong signal to match
        let weighted = keyword_ratio * WEIGHT_KEYWORD
            + desc_jaccard * WEIGHT_DESCRIPTION
            + trigger_ratio * WEIGHT_TRIGGER;
        let max_signal = keyword_ratio.max(desc_jaccard).max(trigger_ratio);
        let combined = weighted.max(max_signal * SINGLE_SIGNAL_FACTOR);

        match &best {
            Some((_, best_score)) if combined > *best_score && combined > MATCH_THRESHOLD => {
                best = Some((skill.name.clone(), combined));
            }
            None if combined > MATCH_THRESHOLD => {
                best = Some((skill.name.clone(), combined));
            }
            _ => {}
        }
    }

    best.map(|(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, description: &str) -> ExistingSkill {
        skill_with_triggers(name, description, vec![])
    }

    fn skill_with_triggers(name: &str, description: &str, triggers: Vec<&str>) -> ExistingSkill {
        ExistingSkill {
            name: name.to_string(),
            description: description.to_string(),
            trigger_phrases: triggers.into_iter().map(|s| s.to_string()).collect(),
            path: format!("~/.claude/skills/{name}/SKILL.md"),
        }
    }

    fn cluster(representative: &str) -> Cluster {
        cluster_with_samples(representative, vec![representative])
    }

    fn cluster_with_samples(representative: &str, samples: Vec<&str>) -> Cluster {
        Cluster {
            id: 0,
            representative: representative.to_string(),
            sample_raw: representative.to_string(),
            sample_raws: samples.into_iter().map(|s| s.to_string()).collect(),
            messages: Vec::new(),
            frequency: 5,
            project_count: 2,
            score: 10.0,
        }
    }

    // --- extract_skill_description ---

    #[test]
    fn extract_description_from_frontmatter() {
        let content = "---\nname: test\ndescription: \"A test skill\"\n---\n# Body\n";
        assert_eq!(extract_description_from_content(content), "A test skill");
    }

    #[test]
    fn extract_description_fallback() {
        assert_eq!(
            extract_description_from_content("Some content here\nMore lines\n"),
            "Some content here"
        );
    }

    #[test]
    fn extract_description_empty() {
        assert_eq!(extract_description_from_content(""), "");
    }

    // --- extract_triggers_from_content ---

    #[test]
    fn extract_triggers_from_quoted_phrases() {
        let content = "Use when user says \"commit and push\" or \"lint and push\" to the repo.\n";
        let triggers = extract_triggers_from_content(content);
        assert!(triggers.contains(&"commit and push".to_string()));
        assert!(triggers.contains(&"lint and push".to_string()));
    }

    #[test]
    fn extract_triggers_skips_code_like_content() {
        let content = "Example: \"function() { return 1; }\" and \"commit push\"\n";
        let triggers = extract_triggers_from_content(content);
        assert!(!triggers.iter().any(|t| t.contains('{')));
        assert!(triggers.contains(&"commit push".to_string()));
    }

    #[test]
    fn extract_triggers_empty_content() {
        assert!(extract_triggers_from_content("").is_empty());
    }

    // --- find_existing_match ---

    #[test]
    fn matches_when_keywords_overlap() {
        let skills = vec![skill("commit-push", "Commit and push")];
        let c = cluster("commit push to main");
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, Some("commit-push".to_string()));
    }

    #[test]
    fn no_match_when_keywords_differ() {
        let skills = vec![skill("deploy-staging", "Deploy to staging")];
        let c = cluster("commit push to main");
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, None);
    }

    #[test]
    fn matches_via_description_similarity() {
        let skills = vec![skill(
            "rust-lint",
            "Run cargo fmt, cargo clippy, and cargo check on the project",
        )];
        let c = cluster("cargo fmt && cargo clippy && cargo check");
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, Some("rust-lint".to_string()));
    }

    #[test]
    fn matches_via_trigger_phrases() {
        let skills = vec![skill_with_triggers(
            "cpm",
            "Commit push and create MR",
            vec!["commit and push", "commit push", "create a merge request"],
        )];
        let c = cluster_with_samples("commit push", vec!["commit and push to remote"]);
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, Some("cpm".to_string()));
    }

    #[test]
    fn matches_via_sample_raws_not_just_representative() {
        let skills = vec![skill(
            "lint-check",
            "Run the full Rust lint pipeline with cargo fmt clippy check",
        )];
        // Representative is normalized/vague, but samples contain matching words
        let c = cluster_with_samples(
            "run checks",
            vec!["cargo fmt && cargo clippy && cargo check"],
        );
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, Some("lint-check".to_string()));
    }

    #[test]
    fn no_match_empty_skills() {
        let c = cluster("commit push");
        let result = find_existing_match(&c, &[]);
        assert_eq!(result, None);
    }

    #[test]
    fn skills_with_only_short_parts_dont_match() {
        let skills = vec![skill("do-it", "Do it")];
        let c = cluster("do it now");
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, None);
    }
}
