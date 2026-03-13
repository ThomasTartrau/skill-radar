use std::fs;
use std::path::Path;

use strsim::jaro_winkler;

use crate::types::{Cluster, ExistingSkill};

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
                    let description = extract_skill_description(&skill_md);
                    skills.push(ExistingSkill {
                        name,
                        description,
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
                        path: path.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }

    skills
}

fn extract_skill_description(path: &Path) -> String {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return String::new(),
    };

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

pub fn find_existing_match(cluster: &Cluster, skills: &[ExistingSkill]) -> Option<String> {
    let repr_lower = cluster.representative.to_lowercase();
    let repr_words: Vec<&str> = repr_lower.split_whitespace().collect();

    let mut best: Option<(String, f64)> = None;

    for skill in skills {
        let name_lower = skill.name.to_lowercase();

        // Check if skill name keywords appear in the representative
        let name_parts: Vec<&str> = name_lower.split('-').collect();
        let keyword_hits = name_parts
            .iter()
            .filter(|part| part.len() > 3)
            .filter(|part| repr_words.iter().any(|w| *w == **part))
            .count();

        let meaningful_parts = name_parts.iter().filter(|p| p.len() > 3).count();
        let keyword_ratio = if meaningful_parts > 0 {
            keyword_hits as f64 / meaningful_parts as f64
        } else {
            0.0
        };

        // Only match if at least half the skill name keywords appear in the message
        if keyword_ratio < 0.5 {
            continue;
        }

        let sim = jaro_winkler(&repr_lower, &name_lower).max(keyword_ratio);

        match &best {
            Some((_, best_score)) if sim > *best_score && sim > 0.5 => {
                best = Some((skill.name.clone(), sim));
            }
            None if sim > 0.5 => {
                best = Some((skill.name.clone(), sim));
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
        ExistingSkill {
            name: name.to_string(),
            description: description.to_string(),
            path: format!("~/.claude/skills/{name}/SKILL.md"),
        }
    }

    fn cluster(representative: &str) -> Cluster {
        Cluster {
            id: 0,
            representative: representative.to_string(),
            sample_raw: representative.to_string(),
            sample_raws: vec![representative.to_string()],
            messages: Vec::new(),
            frequency: 5,
            project_count: 2,
            score: 10.0,
        }
    }

    // --- extract_skill_description ---

    #[test]
    fn extract_description_from_frontmatter() {
        let dir = tempfile::tempdir().unwrap();
        let skill_md = dir.path().join("SKILL.md");
        fs::write(
            &skill_md,
            "---\nname: test\ndescription: \"A test skill\"\n---\n# Body\n",
        )
        .unwrap();
        assert_eq!(extract_skill_description(&skill_md), "A test skill");
    }

    #[test]
    fn extract_description_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let skill_md = dir.path().join("SKILL.md");
        fs::write(&skill_md, "Some content here\nMore lines\n").unwrap();
        assert_eq!(extract_skill_description(&skill_md), "Some content here");
    }

    #[test]
    fn extract_description_missing_file() {
        let path = Path::new("/nonexistent/SKILL.md");
        assert_eq!(extract_skill_description(path), "");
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
    fn ignores_short_keywords() {
        // "ai" is only 2 chars, should be ignored
        let skills = vec![skill("detect-ai", "Detect AI text")];
        let c = cluster("detect problems in the code");
        let result = find_existing_match(&c, &skills);
        // "detect" (6 chars) matches, but "ai" is skipped (too short)
        // keyword_ratio = 1/1 = 1.0, so it should match based on "detect"
        assert!(result.is_some());
    }

    #[test]
    fn no_match_empty_skills() {
        let c = cluster("commit push");
        let result = find_existing_match(&c, &[]);
        assert_eq!(result, None);
    }

    #[test]
    fn skills_with_only_short_parts_dont_match() {
        // All parts are <= 3 chars, meaningful_parts = 0, keyword_ratio = 0.0
        let skills = vec![skill("do-it", "Do it")];
        let c = cluster("do it now");
        let result = find_existing_match(&c, &skills);
        assert_eq!(result, None);
    }
}
