use std::fs;
use std::path::PathBuf;
use std::process::Command;

use colored::Colorize;

use crate::cache::cache_dir;

const SKILL_CREATOR_GITHUB_URL: &str = "https://raw.githubusercontent.com/anthropics/claude-plugins-official/main/plugins/skill-creator/skills/skill-creator/SKILL.md";

/// Find skill-creator SKILL.md: local cache > ~/.skill-radar cache > download from GitHub
fn get_skill_creator_content() -> Result<String, Box<dyn std::error::Error>> {
    // 1. Check our own cache first
    let cached = cache_dir().join("skill-creator-SKILL.md");
    if cached.exists() {
        let content = fs::read_to_string(&cached)
            .map_err(|e| format!("Failed to read cached skill-creator: {e}"))?;
        if !content.is_empty() {
            eprintln!("  {} Using cached skill-creator", "~".cyan());
            return Ok(content);
        }
    }

    // 2. Search local plugin cache
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let plugins_dir = home.join(".claude/plugins/cache");
    if plugins_dir.is_dir() {
        let found = find_skill_creator_in(&plugins_dir);
        if let Some(path) = found {
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            if !content.is_empty() {
                // Cache it
                fs::write(&cached, &content).ok();
                eprintln!(
                    "  {} Found skill-creator locally: {}",
                    "~".cyan(),
                    path.display()
                );
                return Ok(content);
            }
        }
    }

    // 3. Download from GitHub
    eprintln!(
        "  {} skill-creator not found locally, downloading from GitHub...",
        "~".cyan()
    );

    let output = Command::new("curl")
        .arg("-sL")
        .arg(SKILL_CREATOR_GITHUB_URL)
        .output()
        .map_err(|e| format!("Failed to run curl: {e}"))?;

    if !output.status.success() {
        return Err("Failed to download skill-creator from GitHub".into());
    }

    let content = String::from_utf8_lossy(&output.stdout).to_string();
    if content.is_empty() || !content.contains("skill-creator") {
        return Err("Downloaded content doesn't look like skill-creator".into());
    }

    // Cache for next time
    fs::create_dir_all(cache_dir()).ok();
    fs::write(&cached, &content).ok();
    eprintln!("  {} Downloaded and cached skill-creator", "OK".green());

    Ok(content)
}

/// Recursively find skill-creator/SKILL.md in the plugins cache
fn find_skill_creator_in(dir: &std::path::Path) -> Option<PathBuf> {
    let walker = fs::read_dir(dir).ok()?;
    for entry in walker.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "skill-creator" {
                // Check for SKILL.md inside skills/skill-creator/
                let skill_md = path.join("skills/skill-creator/SKILL.md");
                if skill_md.exists() {
                    return Some(skill_md);
                }
                // Direct SKILL.md
                let direct = path.join("SKILL.md");
                if direct.exists() {
                    return Some(direct);
                }
            }
            // Recurse
            if let Some(found) = find_skill_creator_in(&path) {
                return Some(found);
            }
        }
    }
    None
}

pub fn create_skill_with_claude(
    name: &str,
    description: &str,
    samples: &[String],
    frequency: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    // Get skill-creator content
    let skill_creator_content = get_skill_creator_content()?;

    let samples_text = samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let truncated: String = if s.chars().count() > 200 {
                let t: String = s.chars().take(200).collect();
                format!("{t}...")
            } else {
                s.clone()
            };
            format!("  {}. \"{}\"", i + 1, truncated)
        })
        .collect::<Vec<_>>()
        .join("\n");

    // Build system prompt with skill-creator knowledge
    let system_prompt = format!(
        "You are a skill creator for Claude Code. Use the following skill-creator guide as reference for how to write high-quality skills:\n\n\
         <skill-creator-guide>\n{skill_creator_content}\n</skill-creator-guide>\n\n\
         Your job is to create a single, focused SKILL.md file. Follow the SKILL.md format from the guide:\n\
         - YAML frontmatter with name and description (make the description pushy for good triggering)\n\
         - Clear workflow steps in the body\n\
         - Keep it under 200 lines — this is a simple automation skill, not a complex workflow\n\
         - Write the file to ~/.claude/skills/{name}/SKILL.md"
    );

    let user_prompt = format!(
        r#"Create a skill called "{name}".

## Context
Detected by `skill-radar`: {frequency} repeated user messages across multiple sessions.

## User messages that triggered this pattern
{samples_text}

## Intent
{description}

Create the SKILL.md now. Be concise, focused, and make the description trigger-friendly."#
    );

    eprintln!("  {} Launching Claude to create /{name}...", "~".cyan());
    println!();

    let status = Command::new("claude")
        .arg("-p")
        .arg(&user_prompt)
        .arg("--system-prompt")
        .arg(&system_prompt)
        .arg("--allowedTools")
        .arg("Edit,Write,Read,Glob,Grep,Bash")
        .env_remove("CLAUDECODE")
        .status();

    match status {
        Ok(s) if s.success() => {
            println!();
            println!("  {} Skill /{} created!", "OK".green().bold(), name);
            println!(
                "  Check: {}",
                format!("~/.claude/skills/{}/SKILL.md", name).cyan()
            );
            Ok(())
        }
        Ok(s) => Err(format!("Claude exited with status: {}", s).into()),
        Err(e) => Err(format!("Failed to launch claude: {e}").into()),
    }
}
