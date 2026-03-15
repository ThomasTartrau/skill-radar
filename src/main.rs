mod cache;
mod cluster;
mod existing;
mod filter;
mod generate;
mod parser;
mod scorer;
mod suggest;
mod types;

use std::io::Write as IoWrite;
use std::process::Command;

use clap::Parser;
use colored::Colorize;
use console::Term;
use dialoguer::{MultiSelect, Select};

use crate::cache::{claude_dir, write_cache};
use crate::cluster::cluster_messages;
use crate::filter::filter_and_normalize;
use crate::generate::create_skill_with_claude;
use crate::parser::{discover_sessions, extract_messages};
use crate::scorer::score_clusters;
use crate::suggest::{display_suggestions, generate_suggestions};
use crate::types::{truncate, ScanCache};

#[derive(Parser)]
#[command(
    name = "skill-radar",
    about = "Detect repetitive patterns in Claude Code sessions and suggest skills to create"
)]
struct Cli {
    /// Similarity threshold for clustering (0.0 - 1.0)
    #[arg(short, long, default_value = "0.75")]
    threshold: f64,

    /// Number of top suggestions to show
    #[arg(short = 'n', long, default_value = "15")]
    top: usize,

    /// Minimum frequency to show
    #[arg(short, long)]
    min_frequency: Option<usize>,

    /// Only scan a specific project (substring match)
    #[arg(short, long)]
    project: Option<String>,

    /// Show sample messages per cluster
    #[arg(short, long)]
    verbose: bool,

    /// Include suggestions that match existing skills (hidden by default)
    #[arg(long)]
    include_existing: bool,
}

fn main() {
    let cli = Cli::parse();

    if let Err(e) = run(cli) {
        eprintln!("{} {}", "Error:".red().bold(), e);
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if !(0.0..=1.0).contains(&cli.threshold) {
        return Err("Threshold must be between 0.0 and 1.0".into());
    }

    let claude = claude_dir();

    // === SCAN ===
    println!();
    println!("{}", "  Scanning Claude Code sessions...".bold());

    let mut sessions = discover_sessions(&claude);
    if let Some(ref filter) = cli.project {
        sessions.retain(|(proj, _)| proj.to_lowercase().contains(&filter.to_lowercase()));
    }
    println!("  Found {} session files", sessions.len());

    let mut all_messages = Vec::new();
    for (project, path) in &sessions {
        let messages = extract_messages(project, path);
        all_messages.extend(messages);
    }

    let normalized = filter_and_normalize(all_messages);
    println!(
        "  Extracted {} user messages (after filtering)",
        normalized.len()
    );

    if normalized.is_empty() {
        println!("  No messages found to analyze.");
        return Ok(());
    }

    // === CLUSTER ===
    println!(
        "  Clustering with threshold {}...",
        format!("{:.2}", cli.threshold).cyan()
    );
    let mut clusters = cluster_messages(normalized, cli.threshold);
    score_clusters(&mut clusters);
    println!(
        "  Found {} patterns with 3+ occurrences",
        format!("{}", clusters.len()).bold()
    );

    // Save cache (build lightweight clusters without full message vecs)
    let cache_clusters = clusters
        .iter()
        .map(|c| crate::types::Cluster {
            id: c.id,
            representative: c.representative.clone(),
            sample_raw: c.sample_raw.clone(),
            sample_raws: c.sample_raws.clone(),
            messages: Vec::new(),
            frequency: c.frequency,
            project_count: c.project_count,
            score: c.score,
        })
        .collect();
    let scan_cache = ScanCache {
        scanned_at: chrono::Utc::now().to_rfc3339(),
        total_sessions: sessions.len(),
        total_messages: clusters.iter().map(|c| c.frequency).sum(),
        clusters: cache_clusters,
    };
    write_cache(&scan_cache)?;

    // === SUGGEST ===
    let all_suggestions = generate_suggestions(&clusters, &claude, cli.top, cli.min_frequency);

    // Filter out suggestions that match existing skills (unless --include-existing)
    let (suggestions, filtered_count) = if cli.include_existing {
        (all_suggestions, 0)
    } else {
        let total = all_suggestions.len();
        let kept: Vec<_> = all_suggestions
            .into_iter()
            .filter(|s| s.existing_match.is_none())
            .collect();
        let filtered = total - kept.len();
        (kept, filtered)
    };

    display_suggestions(
        &suggestions,
        sessions.len(),
        clusters.iter().map(|c| c.frequency).sum(),
        cli.verbose,
        filtered_count,
    );

    if suggestions.is_empty() {
        return Ok(());
    }

    // === INTERACTIVE SELECT ===
    println!();
    let items: Vec<String> = suggestions
        .iter()
        .map(|s| {
            let sample = truncate(&s.cluster.sample_raw, 50);
            format!(
                "/{:<20} {:>3}x used  \"{}\"",
                s.suggested_name, s.cluster.frequency, sample
            )
        })
        .collect();

    println!(
        "  {} Space = toggle, Enter = confirm, Esc = quit",
        "?".cyan()
    );
    println!();

    let term = Term::stderr();
    let lines_before = items.len() + 1; // items + prompt line

    let selected = MultiSelect::new()
        .with_prompt("  Generate")
        .items(&items)
        .interact_opt()
        .map_err(|e| format!("Selection error: {e}"))?;

    let selected = match selected {
        Some(s) if !s.is_empty() => s,
        _ => {
            println!("  Bye!");
            return Ok(());
        }
    };

    // Clear the messy MultiSelect output and print clean summary
    term.clear_last_lines(lines_before + 1).ok();

    let chosen: Vec<_> = selected.iter().map(|&i| &suggestions[i]).collect();

    println!(
        "  {} Selected {} skill{}:",
        "✓".green().bold(),
        chosen.len(),
        if chosen.len() > 1 { "s" } else { "" }
    );
    for s in &chosen {
        println!(
            "    - {}  ({}x)",
            format!("/{}", s.suggested_name).green().bold(),
            s.cluster.frequency
        );
    }

    // === ACTION SELECT ===
    println!();
    let actions = vec!["Generate skills with Claude", "Copy data to clipboard"];
    let action = Select::new()
        .with_prompt("  Action")
        .items(&actions)
        .default(0)
        .interact_opt()
        .map_err(|e| format!("Selection error: {e}"))?;

    match action {
        Some(0) => generate_skills(&chosen),
        Some(1) => copy_to_clipboard(&chosen),
        _ => {
            println!("  Bye!");
            Ok(())
        }
    }
}

fn generate_skills(chosen: &[&crate::types::Suggestion]) -> Result<(), Box<dyn std::error::Error>> {
    println!();
    println!(
        "  {} Generating {} skill{}:",
        "~".cyan(),
        chosen.len(),
        if chosen.len() > 1 { "s" } else { "" }
    );
    for s in chosen {
        println!("    - {}", format!("/{}", s.suggested_name).green().bold());
    }
    println!();

    for (i, suggestion) in chosen.iter().enumerate() {
        println!(
            "  {} [{}/{}] Creating /{}...",
            "~".cyan(),
            i + 1,
            chosen.len(),
            suggestion.suggested_name.bold()
        );

        let samples: Vec<String> = suggestion.cluster.sample_raws.clone();

        let result = create_skill_with_claude(
            &suggestion.suggested_name,
            &suggestion.description,
            &samples,
            suggestion.cluster.frequency,
        );

        match result {
            Ok(()) => println!(
                "  {} /{} created",
                "OK".green().bold(),
                suggestion.suggested_name
            ),
            Err(e) => eprintln!(
                "  {} /{} failed: {}",
                "!".red().bold(),
                suggestion.suggested_name,
                e
            ),
        }
        println!();
    }

    println!(
        "  {} Done! {} skill{} generated.",
        "OK".green().bold(),
        chosen.len(),
        if chosen.len() > 1 { "s" } else { "" }
    );
    Ok(())
}

fn copy_to_clipboard(
    chosen: &[&crate::types::Suggestion],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut output = String::new();

    for s in chosen {
        output.push_str(&format!("## /{}\n\n", s.suggested_name));
        output.push_str(&format!(
            "- **Frequency**: {} times across {} projects\n",
            s.cluster.frequency, s.cluster.project_count
        ));
        output.push_str(&format!("- **Score**: {:.1}\n", s.cluster.score));
        output.push_str("- **Examples**:\n");
        for sample in &s.cluster.sample_raws {
            output.push_str(&format!("  - \"{}\"\n", sample));
        }
        output.push('\n');
    }

    let clip_cmd = if cfg!(target_os = "macos") {
        "pbcopy"
    } else if cfg!(target_os = "linux") {
        if std::env::var("WAYLAND_DISPLAY").is_ok() {
            "wl-copy"
        } else {
            "xclip"
        }
    } else {
        return Err("Clipboard not supported on this platform".into());
    };

    let mut cmd = Command::new(clip_cmd);
    if clip_cmd == "xclip" {
        cmd.arg("-selection").arg("clipboard");
    }
    let mut child = cmd
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run {clip_cmd}: {e}"))?;

    child
        .stdin
        .as_mut()
        .ok_or("Failed to open clipboard stdin")?
        .write_all(output.as_bytes())
        .map_err(|e| format!("Failed to write to clipboard: {e}"))?;

    child
        .wait()
        .map_err(|e| format!("Clipboard command failed: {e}"))?;

    println!(
        "  {} Copied {} skill{} data to clipboard!",
        "OK".green().bold(),
        chosen.len(),
        if chosen.len() > 1 { "s" } else { "" }
    );
    Ok(())
}
