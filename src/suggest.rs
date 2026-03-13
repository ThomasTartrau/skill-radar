use std::process::Command;

use colored::Colorize;

use crate::existing::{discover_existing_skills, find_existing_match};
use crate::types::{Cluster, Suggestion};

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() > max_chars {
        let t: String = s.chars().take(max_chars).collect();
        format!("{t}...")
    } else {
        s.to_string()
    }
}

pub fn generate_suggestions(
    clusters: &[Cluster],
    claude_dir: &std::path::Path,
    top: usize,
    min_freq: Option<usize>,
) -> Vec<Suggestion> {
    let existing = discover_existing_skills(claude_dir);
    let min = min_freq.unwrap_or(3);

    let filtered: Vec<&Cluster> = clusters
        .iter()
        .filter(|c| c.frequency >= min)
        .take(top)
        .collect();

    // Generate names via Claude in one batch call
    let mut names = generate_names_with_claude(&filtered);
    deduplicate_names(&mut names);

    filtered
        .into_iter()
        .enumerate()
        .map(|(i, cluster)| {
            let existing_match = find_existing_match(cluster, &existing);
            let suggested_name = names
                .get(i)
                .cloned()
                .unwrap_or_else(|| fallback_name(&cluster.representative));
            let description = generate_description(cluster);

            Suggestion {
                rank: i + 1,
                suggested_name,
                description,
                cluster: cluster.clone(),
                existing_match,
            }
        })
        .collect()
}

/// Call `claude` CLI once to name all clusters
fn generate_names_with_claude(clusters: &[&Cluster]) -> Vec<String> {
    if clusters.is_empty() {
        return Vec::new();
    }

    // Build the prompt with all cluster samples
    let mut prompt = String::from(
        "You are naming CLI slash commands (skills) for a Claude Code user.\n\
         For each numbered message pattern below, generate a short kebab-case skill name (2-3 words max).\n\
         The name should capture the ACTION/INTENT, not the specific content.\n\
         Examples: commit-push, rust-lint, check-reviews, open-fork, web-research, plan-fix\n\n\
         Rules:\n\
         - kebab-case only, lowercase\n\
         - 2-3 words maximum\n\
         - Describe what the user WANTS TO DO, not what they say\n\
         - No generic names like 'do-task' or 'run-command'\n\n\
         Reply with ONLY the names, one per line, numbered to match. No explanations.\n\n",
    );

    for (i, cluster) in clusters.iter().enumerate() {
        let sample = truncate(&cluster.sample_raw, 200);
        prompt.push_str(&format!("{}. \"{}\"\n", i + 1, sample));
    }

    eprintln!("  {} Generating skill names with Claude...", "~".cyan());

    let output = Command::new("claude")
        .arg("-p")
        .arg(&prompt)
        .arg("--model")
        .arg("haiku")
        .env_remove("CLAUDECODE")
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let response = String::from_utf8_lossy(&out.stdout).to_string();
            parse_claude_names(&response, clusters.len())
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            eprintln!("  {} Claude naming failed: {}", "!".yellow(), stderr.trim());
            clusters
                .iter()
                .map(|c| fallback_name(&c.representative))
                .collect()
        }
        Err(e) => {
            eprintln!("  {} Could not run claude CLI: {}", "!".yellow(), e);
            clusters
                .iter()
                .map(|c| fallback_name(&c.representative))
                .collect()
        }
    }
}

/// Sanitize a skill name to only allow [a-z0-9-]
fn sanitize_skill_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Parse Claude's response: expect lines like "1. commit-push" or just "commit-push"
fn parse_claude_names(response: &str, expected: usize) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();

    for line in response.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Strip leading number + punctuation: "1. commit-push" -> "commit-push"
        let raw = trimmed
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim_start_matches(['.', ')', ':', ' '])
            .trim()
            .trim_matches('`')
            .trim_matches('/')
            .to_lowercase();

        let name = sanitize_skill_name(&raw);

        if !name.is_empty() && name.len() < 40 {
            names.push(name);
        }

        if names.len() >= expected {
            break;
        }
    }

    // Pad with fallback if Claude returned fewer names than expected
    while names.len() < expected {
        names.push("unnamed-skill".to_string());
    }

    names
}

/// Deduplicate skill names by appending -2, -3, etc.
fn deduplicate_names(names: &mut [String]) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for name in names.iter_mut() {
        let count = seen.entry(name.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            *name = format!("{}-{}", name, count);
        }
    }
}

/// Simple fallback if Claude is unavailable
fn fallback_name(representative: &str) -> String {
    let clean: String = representative
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();

    let words: Vec<&str> = clean
        .split_whitespace()
        .filter(|w| w.len() > 2)
        .take(3)
        .collect();

    if words.is_empty() {
        "unnamed-skill".to_string()
    } else {
        sanitize_skill_name(&words.join("-").to_lowercase())
    }
}

fn generate_description(cluster: &Cluster) -> String {
    truncate(&cluster.sample_raw, 100)
}

pub fn display_suggestions(
    suggestions: &[Suggestion],
    total_sessions: usize,
    total_messages: usize,
    verbose: bool,
) {
    println!();
    println!(
        "{}",
        format!(
            "  Skill Suggestions (from {} sessions, {} messages)",
            total_sessions, total_messages
        )
        .bold()
    );
    println!("  {}", "─".repeat(55));
    println!();

    if suggestions.is_empty() {
        println!("  No patterns detected with enough frequency.");
        println!("  Try lowering the threshold: skill-radar scan --threshold 0.65");
        return;
    }

    for s in suggestions {
        let rank_str = format!("  #{:<3}", s.rank).bold().cyan();
        let name_str = format!("/{}", s.suggested_name).bold().green();

        let display_raw = truncate(&s.cluster.sample_raw, 120);
        println!("{} {}", rank_str, format!("\"{}\"", display_raw).dimmed());
        println!(
            "       Frequency: {} across {} project{} | Score: {:.1}",
            format!("{}", s.cluster.frequency).bold(),
            s.cluster.project_count,
            if s.cluster.project_count > 1 { "s" } else { "" },
            s.cluster.score
        );
        println!("       Suggested skill: {}", name_str);

        if let Some(ref existing) = s.existing_match {
            println!(
                "       {} Similar to existing: /{}",
                "!".yellow().bold(),
                existing.yellow()
            );
        }

        if verbose && !s.cluster.sample_raws.is_empty() {
            println!("       {}:", "Samples".dimmed());
            for (i, sample) in s.cluster.sample_raws.iter().take(3).enumerate() {
                let truncated = truncate(sample, 100);
                println!("         {}. {}", i + 1, truncated.dimmed());
            }
        }
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- sanitize_skill_name ---

    #[test]
    fn sanitize_normal_name() {
        assert_eq!(sanitize_skill_name("commit-push"), "commit-push");
    }

    #[test]
    fn sanitize_strips_special_chars() {
        assert_eq!(sanitize_skill_name("foo/bar..baz"), "foo-bar--baz");
    }

    #[test]
    fn sanitize_strips_path_traversal() {
        assert_eq!(sanitize_skill_name("../../etc/passwd"), "etc-passwd");
    }

    #[test]
    fn sanitize_empty_string() {
        assert_eq!(sanitize_skill_name(""), "");
    }

    #[test]
    fn sanitize_all_special() {
        assert_eq!(sanitize_skill_name("///"), "");
    }

    #[test]
    fn sanitize_trims_leading_trailing_dashes() {
        assert_eq!(sanitize_skill_name("--foo-bar--"), "foo-bar");
    }

    // --- parse_claude_names ---

    #[test]
    fn parse_numbered_lines() {
        let response = "1. commit-push\n2. rust-lint\n3. open-fork\n";
        let names = parse_claude_names(response, 3);
        assert_eq!(names, vec!["commit-push", "rust-lint", "open-fork"]);
    }

    #[test]
    fn parse_bare_names() {
        let response = "commit-push\nrust-lint\n";
        let names = parse_claude_names(response, 2);
        assert_eq!(names, vec!["commit-push", "rust-lint"]);
    }

    #[test]
    fn parse_with_backticks_and_slashes() {
        let response = "1. `/commit-push`\n2. /rust-lint\n";
        let names = parse_claude_names(response, 2);
        assert_eq!(names, vec!["commit-push", "rust-lint"]);
    }

    #[test]
    fn parse_pads_missing_names() {
        let response = "1. commit-push\n";
        let names = parse_claude_names(response, 3);
        assert_eq!(names, vec!["commit-push", "unnamed-skill", "unnamed-skill"]);
    }

    #[test]
    fn parse_skips_empty_lines() {
        let response = "\n\n1. commit-push\n\n2. rust-lint\n\n";
        let names = parse_claude_names(response, 2);
        assert_eq!(names, vec!["commit-push", "rust-lint"]);
    }

    #[test]
    fn parse_stops_at_expected() {
        let response = "1. a\n2. b\n3. c\n4. d\n";
        let names = parse_claude_names(response, 2);
        assert_eq!(names, vec!["a", "b"]);
    }

    #[test]
    fn parse_sanitizes_output() {
        let response = "1. foo/bar\n2. ../hack\n";
        let names = parse_claude_names(response, 2);
        assert_eq!(names, vec!["foo-bar", "hack"]);
    }

    // --- deduplicate_names ---

    #[test]
    fn dedup_unique_names() {
        let mut names = vec!["a".into(), "b".into(), "c".into()];
        deduplicate_names(&mut names);
        assert_eq!(names, vec!["a", "b", "c"]);
    }

    #[test]
    fn dedup_duplicates() {
        let mut names = vec!["foo".into(), "foo".into(), "bar".into()];
        deduplicate_names(&mut names);
        assert_eq!(names, vec!["foo", "foo-2", "bar"]);
    }

    #[test]
    fn dedup_triples() {
        let mut names = vec!["x".into(), "x".into(), "x".into()];
        deduplicate_names(&mut names);
        assert_eq!(names, vec!["x", "x-2", "x-3"]);
    }

    // --- fallback_name ---

    #[test]
    fn fallback_generates_from_words() {
        assert_eq!(fallback_name("commit and push"), "commit-and-push");
    }

    #[test]
    fn fallback_skips_short_words() {
        assert_eq!(fallback_name("do it now please"), "now-please");
    }

    #[test]
    fn fallback_limits_to_three_words() {
        assert_eq!(
            fallback_name("this very long representative message here"),
            "this-very-long"
        );
    }

    #[test]
    fn fallback_empty_input() {
        assert_eq!(fallback_name(""), "unnamed-skill");
    }

    #[test]
    fn fallback_only_short_words() {
        assert_eq!(fallback_name("do it"), "unnamed-skill");
    }

    // --- truncate ---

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
