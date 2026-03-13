<div align="center">

```
  ███████╗██╗  ██╗██╗██╗     ██╗         ██████╗  █████╗ ██████╗  █████╗ ██████╗
  ██╔════╝██║ ██╔╝██║██║     ██║         ██╔══██╗██╔══██╗██╔══██╗██╔══██╗██╔══██╗
  ███████╗█████╔╝ ██║██║     ██║         ██████╔╝███████║██║  ██║███████║██████╔╝
  ╚════██║██╔═██╗ ██║██║     ██║         ██╔══██╗██╔══██║██║  ██║██╔══██║██╔══██╗
  ███████║██║  ██╗██║███████╗███████╗    ██║  ██║██║  ██║██████╔╝██║  ██║██║  ██║
  ╚══════╝╚═╝  ╚═╝╚═╝╚══════╝╚══════╝    ╚═╝  ╚═╝╚═╝  ╚═╝╚═════╝ ╚═╝  ╚═╝╚═╝  ╚═╝
```

# skill-radar

[![CI](https://img.shields.io/gitlab/pipeline-status/thomastartrau%2Fskill-radar?branch=main&style=for-the-badge&logo=gitlab&logoColor=white&label=CI)](https://gitlab.com/thomastartrau/skill-radar/-/pipelines)
[![Crates.io](https://img.shields.io/crates/v/skill-radar?style=for-the-badge&logo=rust&logoColor=white)](https://crates.io/crates/skill-radar)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg?style=for-the-badge)](LICENSE)

**Detect repetitive patterns in your Claude Code sessions and generate skills automatically**

*Stop repeating yourself. Let skill-radar find the patterns and create the skills for you.*

[How it works](#how-it-works) •
[Install](#install) •
[Usage](#usage) •
[Options](#options) •
[How skills are generated](#how-skills-are-generated)

</div>

---

## The problem

You use Claude Code every day. You type the same instructions over and over: "commit & push", "run lints then fix", "open the fork", "check the reviews"... Each time, Claude starts from scratch. No memory, no shortcut.

Skills solve this — but you don't know which ones to create, and writing them by hand takes time.

## What skill-radar does

It scans all your Claude Code session transcripts, clusters similar user messages, scores them by frequency and spread, then lets you generate skills with one click.

```
~/.claude/projects/**/*.jsonl
        │
        ▼
┌──────────────┐     ┌──────────────┐     ┌──────────────┐
│  Parse JSONL │────▶│   Cluster    │────▶│    Score     │
│  & filter    │     │  (Jaccard +  │     │  freq × proj │
│  user msgs   │     │  Levenshtein)│     │  × complexity│
└──────────────┘     └──────────────┘     └──────────────┘
        │
        ▼
┌──────────────┐     ┌──────────────┐     ┌──────────────┐
│ Name skills  │────▶│  Interactive │────▶│  Generate    │
│ (Claude      │     │  select      │     │  SKILL.md    │
│  Haiku)      │     │  (checkbox)  │     │  with Claude │
└──────────────┘     └──────────────┘     └──────────────┘
```

## Install

```bash
cargo install skill-radar
```

Or build from source:

```bash
git clone https://gitlab.com/thomastartrau/skill-radar.git
cd skill-radar
cargo build --release
# Binary at target/release/skill-radar
```

### Prerequisites

- **Rust** 1.70+
- **Claude Code CLI** (`claude`) installed and accessible in PATH

## Usage

```bash
skill-radar
```

That's it. skill-radar scans your sessions, clusters patterns, names them with Claude Haiku, and presents an interactive selection menu.

```
  Scanning Claude Code sessions...
  Found 852 session files
  Extracted 2177 user messages (after filtering)
  Clustering with threshold 0.75...
  Found 23 patterns with 3+ occurrences

  Skill Suggestions (from 852 sessions, 1847 messages)
  ───────────────────────────────────────────────────────

  #1   "commit & push"
       Frequency: 57 across 12 projects | Score: 342.0
       Suggested skill: /commit-push

  #2   "cargo fmt --all && cargo clippy --all-targets -- -D warnings"
       Frequency: 20 across 5 projects | Score: 180.0
       Suggested skill: /lint-push

  ...

  ? Space = toggle, Enter = confirm, Esc = quit

  ✓ Selected 3 skills:
    - /commit-push  (57x)
    - /lint-push  (20x)
    - /open-fork  (16x)

  Action:
  > Generate skills with Claude
    Copy data to clipboard
```

### Generate skills

Select "Generate skills with Claude" and skill-radar will launch a Claude instance for each selected skill, using the official [skill-creator](https://github.com/anthropics/claude-plugins-official) guide as reference. Skills are written to `~/.claude/skills/<name>/SKILL.md`.

### Copy to clipboard

Select "Copy data to clipboard" to get a markdown summary of the selected patterns with frequencies, scores, and sample messages. Useful for manual skill creation or sharing with your team.

## Options

| Flag | Default | Description |
|------|---------|-------------|
| `-t, --threshold` | `0.75` | Similarity threshold for clustering (0.0 - 1.0). Lower = more aggressive grouping |
| `-n, --top` | `15` | Number of top suggestions to show |
| `-m, --min-frequency` | `3` | Minimum occurrences to consider a pattern |
| `-p, --project` | — | Filter to a specific project (substring match) |
| `-v, --verbose` | — | Show sample messages per cluster |

### Examples

```bash
# Only patterns from your "api-server" project
skill-radar --project api-server

# More aggressive clustering, show more results
skill-radar --threshold 0.65 --top 30

# Only high-frequency patterns, with samples
skill-radar --min-frequency 10 --verbose
```

## How it works

### 1. Parsing

Scans all `.jsonl` session files in `~/.claude/projects/`, extracts user messages, skips system messages, subagent files, and continuation markers.

### 2. Filtering & normalization

Messages are filtered by length (10-500 chars) and normalized: URLs, file paths, UUIDs, and issue numbers are replaced with placeholders. This ensures "fix #123" and "fix #456" cluster together.

### 3. Clustering

Messages are grouped using adaptive similarity:
- **Short messages** (<30 chars): 70% Levenshtein + 30% Jaccard similarity
- **Long messages**: Word-level Jaccard only (fast, O(|words|) not O(|chars|^2))

A word-index optimization avoids O(n^2) comparisons — only clusters sharing at least one word are compared.

### 4. Scoring

Each cluster is scored: `frequency × project_spread × length_bonus`

- **Project spread**: Patterns used across multiple projects score higher (up to 3.5x bonus)
- **Length bonus**: Longer messages suggest more complex tasks worth automating (up to 3.0x bonus)

### 5. Naming

Cluster names are generated by Claude Haiku in a single batch call, producing short kebab-case action names like `commit-push`, `lint-fix`, `check-reviews`.

### 6. Existing skill detection

skill-radar scans `~/.claude/skills/` and `~/.claude/commands/` to flag patterns that already have a matching skill, avoiding duplicates.

## How skills are generated

When you select "Generate skills with Claude", skill-radar:

1. Fetches the official `skill-creator` SKILL.md guide (from local cache, plugin cache, or GitHub)
2. Builds a system prompt with the skill-creator guide as reference
3. Launches `claude -p` with the pattern's sample messages, frequency, and intent
4. Claude writes the SKILL.md file to `~/.claude/skills/<name>/SKILL.md`

The generated skill is immediately available in your next Claude Code session via `/<skill-name>`.

## Safety

- Session transcripts are read-only — skill-radar never modifies your `.jsonl` files
- Skill names are sanitized to `[a-z0-9-]` only — no path traversal possible
- Cache stored in `~/.skill-radar/cache.json` contains cluster summaries, not full message content
- Claude processes run with restricted `--allowedTools` (Edit, Write, Read, Glob, Grep, Bash)
- Clipboard integration is cross-platform: `pbcopy` (macOS), `xclip` (X11), `wl-copy` (Wayland)

## License

[MIT](LICENSE)
