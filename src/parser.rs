use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use crate::types::RawMessage;

pub fn discover_sessions(claude_dir: &Path) -> Vec<(String, PathBuf)> {
    let projects_dir = claude_dir.join("projects");
    let mut sessions: Vec<(String, PathBuf)> = Vec::new();

    let entries = match fs::read_dir(&projects_dir) {
        Ok(e) => e,
        Err(_) => return sessions,
    };

    for entry in entries.flatten() {
        let project_path = entry.path();
        if !project_path.is_dir() {
            continue;
        }
        let project_name = entry.file_name().to_string_lossy().to_string();

        let files = match fs::read_dir(&project_path) {
            Ok(f) => f,
            Err(_) => continue,
        };

        for file_entry in files.flatten() {
            let file_path = file_entry.path();
            if file_path.is_file()
                && file_path.extension().and_then(|e| e.to_str()) == Some("jsonl")
            {
                sessions.push((project_name.clone(), file_path));
            } else if file_path.is_dir() {
                let dir_name = file_entry.file_name().to_string_lossy().to_string();
                if dir_name == "subagents" || dir_name == "memory" || dir_name == "tool-results" {
                    continue;
                }
                let nested_files = match fs::read_dir(&file_path) {
                    Ok(f) => f,
                    Err(_) => continue,
                };
                for nf in nested_files.flatten() {
                    let nf_path = nf.path();
                    if nf_path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                        sessions.push((project_name.clone(), nf_path));
                    }
                }
            }
        }
    }

    sessions
}

pub fn extract_messages(project: &str, path: &Path) -> Vec<RawMessage> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let reader = BufReader::new(file);
    let session_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    let mut messages = Vec::new();

    for line in reader.lines().map_while(Result::ok) {
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let msg_type = value.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if msg_type != "user" {
            continue;
        }

        let message = match value.get("message") {
            Some(m) => m,
            None => continue,
        };

        let role = message.get("role").and_then(|r| r.as_str()).unwrap_or("");
        if role != "user" {
            continue;
        }

        let content = match message.get("content") {
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => continue,
        };

        let timestamp = value
            .get("timestamp")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();

        messages.push(RawMessage {
            content,
            session_id: session_id.clone(),
            project: project.to_string(),
            timestamp,
        });
    }

    messages
}
