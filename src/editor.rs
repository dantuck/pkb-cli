//! The editor kb opens: $EDITOR, else the one saved with `kb config editor`.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Whether `name` is a program on PATH, or a path to one.
pub fn which(name: &str) -> bool {
    if name.contains(std::path::MAIN_SEPARATOR) {
        return Path::new(name).is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

fn setting() -> Option<String> {
    if let Ok(editor) = std::env::var("EDITOR") {
        if !editor.is_empty() {
            return Some(editor);
        }
    }
    let dir = std::env::var_os("KB_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Some(PathBuf::from(home).join(".config/kb"))
        })?;
    let text = std::fs::read_to_string(dir.join("config.json")).ok()?;
    let config: serde_json::Value = serde_json::from_str(&text).ok()?;
    config["editor"]
        .as_str()
        .filter(|editor| !editor.is_empty())
        .map(String::from)
}

/// The command to run, split into program and arguments; None if no editor is set.
pub fn command() -> Option<Vec<String>> {
    let editor = setting()?;
    let parts = shlex::split(&editor).filter(|parts| !parts.is_empty())?;
    // a single path with a space in it, unquoted
    if !which(&parts[0]) && Path::new(&editor).exists() {
        return Some(vec![editor]);
    }
    Some(parts)
}

/// Run the editor on `file` and return its exit code.
pub fn open(command: &[String], file: &Path) -> Result<i32, String> {
    let status = Command::new(&command[0])
        .args(&command[1..])
        .arg(file)
        .status()
        .map_err(|_| {
            format!(
                "editor '{}' not found on PATH -- fix it with `kb config editor <cmd>`",
                command[0]
            )
        })?;
    Ok(status.code().unwrap_or(1))
}
