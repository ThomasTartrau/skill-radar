use std::fs;
use std::path::PathBuf;

use crate::types::ScanCache;

pub fn cache_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".skill-radar")
}

fn cache_path() -> PathBuf {
    cache_dir().join("cache.json")
}

pub fn write_cache(cache: &ScanCache) -> Result<(), Box<dyn std::error::Error>> {
    let dir = cache_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create cache dir: {e}"))?;
    let json = serde_json::to_string_pretty(cache)
        .map_err(|e| format!("Failed to serialize cache: {e}"))?;
    fs::write(cache_path(), json).map_err(|e| format!("Failed to write cache: {e}"))?;
    Ok(())
}

pub fn claude_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
}
