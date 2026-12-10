//! The editor kb opens: $EDITOR, else the one saved with `kb config editor`.
use std::io::{IsTerminal, Write};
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

/// Whether `editor` can be split into a command.
pub fn usable(editor: &str) -> bool {
    shlex::split(editor).is_some_and(|parts| !parts.is_empty())
}

/// Save the editor preference, or clear it when blank.
pub fn save(editor: &str) -> Result<(), String> {
    let _lock = config::lock()?;
    let mut saved = config::load();
    match editor {
        "" => saved.remove("editor"),
        editor => saved.insert("editor".into(), editor.into()),
    };
    config::save(saved)
}

/// A saved editor that can't be found now is worth saying, but may be found later.
pub fn warn_if_missing(editor: &str) {
    let Some(program) = shlex::split(editor).and_then(|parts| parts.into_iter().next()) else {
        return;
    };
    if !which(&program) && !Path::new(&program).exists() {
        println!("note: '{program}' isn't on PATH right now -- kb will fail to open it until that's fixed.");
    }
}

/// With no editor set and a person at the terminal, ask for one and save it.
fn ask() -> Option<String> {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return None;
    }
    println!(
        "$EDITOR isn't set. Enter an editor command for kb to use (e.g. vim, nano, 'code -w'),"
    );
    print!("or leave blank to skip for now:\neditor> ");
    std::io::stdout().flush().ok()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).ok()?;
    let editor = line.trim();
    if editor.is_empty() {
        return None;
    }
    if !usable(editor) {
        println!("'{editor}' doesn't look like a valid editor command -- not saved.");
        return None;
    }
    save(editor).ok()?;
    println!(
        "saved to {} -- change it any time with `kb config editor <cmd>`.",
        config::path().display()
    );
    warn_if_missing(editor);
    Some(editor.to_string())
}

/// The editor as set, asking for one if there is none.
pub fn chosen_or_ask() -> Option<String> {
    setting().or_else(ask)
}

/// The command to run, split into program and arguments; None if no editor is set.
pub fn command() -> Option<Vec<String>> {
    split(setting()?)
}

/// Like `command`, for a command a person is waiting on.
pub fn command_or_ask() -> Option<Vec<String>> {
    split(chosen_or_ask()?)
}

fn split(editor: String) -> Option<Vec<String>> {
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
