//! kb's machine-local preferences, shared with Python `kb`.
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::repo;

pub fn home() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    PathBuf::from(home.unwrap_or_default())
}

fn path() -> PathBuf {
    let dir = std::env::var_os("KB_CONFIG_DIR").map(PathBuf::from);
    dir.unwrap_or_else(|| home().join(".config/kb"))
        .join("config.json")
}

/// The saved preferences; empty if there are none or they can't be read.
pub fn load() -> Map<String, Value> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Hold across loading, changing and saving, so writers take turns.
pub fn lock() -> Result<std::fs::File, String> {
    let path = path();
    let fail = |error: std::io::Error| error.to_string();
    std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(fail)?;
    repo::lock(&path.with_extension("json.lock")).map_err(fail)
}

pub fn save(mut config: Map<String, Value>) -> Result<(), String> {
    config.sort_keys();
    let text = serde_json::to_string_pretty(&config).map_err(|error| error.to_string())?;
    let (path, fail) = (path(), |error: std::io::Error| error.to_string());
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text + "\n").map_err(fail)?;
    std::fs::rename(&temp, &path).map_err(fail)
}
