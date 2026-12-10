//! `kb`, the Rust port (spec 0004). Commands move over from `pkb_cli/` one at a time.
mod frontmatter;
mod git;
mod new;
mod repo;
#[cfg(test)]
mod testdir;
mod validate;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::json;

use crate::new::NewEntry;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["validate"] => root().map(|root| cmd_validate(&root)),
        ["show", id] if !id.contains(':') => root().and_then(|root| cmd_show(&root, id, false)),
        ["show", id, "--json"] | ["show", "--json", id] if !id.contains(':') => {
            root().and_then(|root| cmd_show(&root, id, true))
        }
        ["new", rest @ ..] => match parse_new(rest) {
            Some((entry, as_json)) => root().map(|root| cmd_new(&root, &entry, as_json)),
            None => {
                eprintln!("usage: kb new {{tutorial,how-to,reference,explanation}} title [--tags TAG,TAG] [--links ID,ID] [--body TEXT] [--json]");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!(
                "error: `kb {}` isn't ported to the Rust kb yet",
                args.join(" ")
            );
            return ExitCode::from(2);
        }
    };
    result.unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    })
}

fn root() -> Result<PathBuf, String> {
    let missing =
        "error: not inside a pkb repo (no .pkb/ directory found), and no central kb at ~/.pkb";
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let start = std::env::current_dir().map_err(|error| format!("error: {error}"))?;
    repo::find_root(&start, &PathBuf::from(home.unwrap_or_default())).ok_or_else(|| missing.into())
}

/// The arguments of `kb new`, or None if they don't make sense.
fn parse_new<'a>(args: &[&'a str]) -> Option<(NewEntry<'a>, bool)> {
    let (mut positional, mut tags, mut links, mut body, mut as_json) =
        (Vec::new(), None, None, None, false);
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        if arg == "--json" {
            as_json = true;
            continue;
        }
        if !arg.starts_with("--") {
            positional.push(arg);
            continue;
        }
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag, value),
            None => (arg, args.next()?),
        };
        match flag {
            "--tags" => tags = Some(value),
            "--links" => links = Some(value),
            "--body" => body = Some(value),
            _ => return None,
        }
    }
    let [kind, title] = positional[..] else {
        return None;
    };
    if !["tutorial", "how-to", "reference", "explanation"].contains(&kind) {
        return None;
    }
    Some((
        NewEntry {
            kind,
            title,
            tags,
            links,
            body,
        },
        as_json,
    ))
}

fn cmd_new(root: &Path, entry: &NewEntry, as_json: bool) -> ExitCode {
    match new::create(root, entry) {
        Ok((id, path)) => {
            let path = root.join(path).display().to_string();
            if as_json {
                println!(
                    "{}",
                    json!({"id": id, "path": path, "type": entry.kind, "title": entry.title})
                );
            } else {
                println!("{path}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if as_json {
                eprintln!("{}", json!({"error": error}));
            } else {
                eprintln!("error: {error}");
            }
            ExitCode::FAILURE
        }
    }
}

fn cmd_validate(root: &Path) -> ExitCode {
    let errors = validate::validate(root);
    if errors.is_empty() {
        println!("validate: OK \u{2014} all frontmatter valid");
        return ExitCode::SUCCESS;
    }
    println!("validate: {} error(s) found\n", errors.len());
    for (path, message) in errors {
        println!("  {path}: {message}");
    }
    ExitCode::FAILURE
}

fn cmd_show(root: &Path, id: &str, as_json: bool) -> Result<ExitCode, String> {
    for path in repo::markdown_files(root) {
        let Ok(text) = repo::read_text(&root.join(&path)) else {
            continue;
        };
        let Ok((fields, body)) = frontmatter::parse(&text) else {
            continue;
        };
        if fields.get("id").and_then(|value| value.as_str()) != Some(id) {
            continue;
        }
        if as_json {
            println!(
                "{}",
                json!({"id": id, "path": path, "frontmatter": fields, "body": body})
            );
        } else {
            print!("{text}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    Err(format!("error: no entry with id '{id}'"))
}
