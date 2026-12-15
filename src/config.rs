//! kb's machine-local preferences, shared with Python `kb`.
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::repo;

pub fn home() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    PathBuf::from(home.unwrap_or_default())
}

pub fn path() -> PathBuf {
    let dir = std::env::var_os("KB_CONFIG_DIR").map(PathBuf::from);
    dir.unwrap_or_else(|| home().join(".config/kb"))
        .join("config.json")
}

/// The saved preferences; empty if there are none or they can't be read.
pub fn load() -> Map<String, Value> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// The releases `kb update` takes: only stable ones, or betas too.
pub const CHANNELS: [&str; 2] = ["stable", "beta"];

/// Where the channel in use was set.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Env,
    Saved,
    Default,
}

/// The channel, and where it came from: `$PKB_CLI_CHANNEL`, else the saved one, else stable.
/// Anything that is not a channel is ignored.
pub fn channel() -> (&'static str, Source) {
    let named = |name: &str| CHANNELS.iter().find(|channel| **channel == name).copied();
    let env = std::env::var("PKB_CLI_CHANNEL").unwrap_or_default();
    if let Some(channel) = named(&env) {
        return (channel, Source::Env);
    }
    let saved = load();
    match saved
        .get("channel")
        .and_then(|v| v.as_str())
        .and_then(named)
    {
        Some(channel) => (channel, Source::Saved),
        None => ("stable", Source::Default),
    }
}

/// Save the channel; false if it is not one.
pub fn set_channel(channel: &str) -> Result<bool, String> {
    if !CHANNELS.contains(&channel) {
        return Ok(false);
    }
    let _lock = lock()?;
    let mut saved = load();
    saved.insert("channel".into(), channel.into());
    save(saved).map(|()| true)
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
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // it holds a secret once phone reminders are set up
    #[cfg(unix)]
    if config.contains_key("push") {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    let _ = std::fs::remove_file(&temp);
    options
        .open(&temp)
        .and_then(|mut file| file.write_all((text + "\n").as_bytes()))
        .map_err(fail)?;
    std::fs::rename(&temp, &path).map_err(fail)
}
