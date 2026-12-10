//! The editor kb opens: $EDITOR, else the one saved with `kb config editor`.
use std::path::Path;
use std::process::Command;

use crate::config;

/// Where a program is, by path or on PATH.
pub fn find(name: &str) -> Option<std::path::PathBuf> {
    if name.contains(std::path::MAIN_SEPARATOR) {
        return Path::new(name).is_file().then(|| name.into());
    }
    // Windows programs are found by name without their ".exe"
    let program = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| [dir.join(name), dir.join(&program)])
        .find(|file| file.is_file())
}

/// Whether `name` is a program on PATH, or a path to one.
pub fn which(name: &str) -> bool {
    find(name).is_some()
}

fn setting() -> Option<String> {
    if let Ok(editor) = std::env::var("EDITOR") {
        if !editor.is_empty() {
            return Some(editor);
        }
    }
    let config = config::load();
    let saved = config.get("editor").and_then(|editor| editor.as_str());
    saved.filter(|editor| !editor.is_empty()).map(String::from)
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
