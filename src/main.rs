//! `kb`, the Rust port (spec 0004). Commands move over from `pkb_cli/` one at a time.
mod frontmatter;
mod git;
mod modify;
mod new;
mod repo;
#[cfg(test)]
mod testdir;
mod validate;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::new::{NewEntry, CORE_TYPES};

/// A command's arguments: positionals, `--flag value` pairs, `--force` and `--json`.
struct Args<'a> {
    words: Vec<&'a str>,
    flags: Vec<(&'a str, &'a str)>,
    json: bool,
    force: bool,
}

impl<'a> Args<'a> {
    /// None if a flag is not in `known` or has no value.
    fn parse(args: &[&'a str], known: &[&str]) -> Option<Self> {
        let mut out = Args {
            words: Vec::new(),
            flags: Vec::new(),
            json: false,
            force: false,
        };
        let mut args = args.iter().copied();
        while let Some(arg) = args.next() {
            if arg == "--json" {
                out.json = true;
            } else if arg == "--force" && known.contains(&arg) {
                out.force = true;
            } else if !arg.starts_with("--") {
                out.words.push(arg);
            } else {
                let (flag, value) = match arg.split_once('=') {
                    Some(pair) => pair,
                    None => (arg, args.next()?),
                };
                if !known.contains(&flag) {
                    return None;
                }
                out.flags.push((flag, value));
            }
        }
        Some(out)
    }

    fn flag(&self, name: &str) -> Option<&'a str> {
        self.flags
            .iter()
            .rev()
            .find(|(flag, _)| *flag == name)
            .map(|(_, value)| *value)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((command, rest)) = args.split_first() else {
        return not_ported(&args);
    };
    run(command, rest).unwrap_or_else(|| not_ported(&args))
}

fn not_ported(args: &[&str]) -> ExitCode {
    eprintln!(
        "error: `kb {}` isn't ported to the Rust kb yet, or its arguments are wrong",
        args.join(" ")
    );
    ExitCode::from(2)
}

/// None for a command, or arguments, this binary does not handle.
fn run(command: &str, rest: &[&str]) -> Option<ExitCode> {
    let known: &[&str] = match command {
        "new" => &["--tags", "--links", "--body"],
        "edit" => &["--body", "--expect-sha256"],
        "mv" => &["--type", "--title"],
        "rm" => &["--force"],
        _ => &[],
    };
    let args = Args::parse(rest, known)?;
    let command: fn(&Path, &Args) -> Result<(), String> = match (command, args.words.as_slice()) {
        ("validate", []) if !args.json => {
            return Some(with_root(false, |root| Ok(cmd_validate(root))))
        }
        ("show", [id]) if !id.contains(':') => cmd_show,
        ("new", [kind, _]) if CORE_TYPES.contains(kind) => cmd_new,
        ("mv", [_])
            if args
                .flag("--type")
                .is_none_or(|kind| CORE_TYPES.contains(&kind)) =>
        {
            cmd_mv
        }
        ("rm", [_]) => cmd_rm,
        ("tag", [] | [_] | [_, "add" | "rm", ..]) => cmd_tag,
        ("link", [] | [_] | [_, "add" | "rm", ..]) => cmd_link,
        ("links", [_]) => cmd_links,
        ("edit", [_]) if args.flag("--body").is_some() => cmd_edit,
        _ => return None,
    };
    Some(with_root(args.json, |root| {
        command(root, &args).map(|()| ExitCode::SUCCESS)
    }))
}

/// Run `command` in the data repo, reporting its error the way `--json` asks.
fn with_root(as_json: bool, command: impl FnOnce(&Path) -> Result<ExitCode, String>) -> ExitCode {
    let root = match root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    command(&root).unwrap_or_else(|error| {
        if as_json {
            eprintln!("{}", json!({"error": error}));
        } else {
            eprintln!("error: {error}");
        }
        ExitCode::FAILURE
    })
}

/// One JSON line under `--json`, else the text.
fn emit(args: &Args, value: Value, text: impl FnOnce() -> String) {
    if args.json {
        println!("{value}");
    } else {
        println!("{}", text());
    }
}

fn root() -> Result<PathBuf, String> {
    let missing =
        "error: not inside a pkb repo (no .pkb/ directory found), and no central kb at ~/.pkb";
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let start = std::env::current_dir().map_err(|error| format!("error: {error}"))?;
    repo::find_root(&start, &PathBuf::from(home.unwrap_or_default())).ok_or_else(|| missing.into())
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

fn cmd_show(root: &Path, args: &Args) -> Result<(), String> {
    let id = args.words[0];
    // a missing entry is a plain-text error here even with --json, as in Python
    let Some(entry) = repo::find(root, id) else {
        eprintln!("error: no entry with id '{id}'");
        std::process::exit(1);
    };
    if args.json {
        println!(
            "{}",
            json!({"id": id, "path": entry.path, "frontmatter": entry.fields, "body": entry.body})
        );
    } else {
        print!(
            "{}",
            repo::read_text(&root.join(&entry.path)).map_err(|error| error.to_string())?
        );
    }
    Ok(())
}

fn cmd_new(root: &Path, args: &Args) -> Result<(), String> {
    let entry = NewEntry {
        kind: args.words[0],
        title: args.words[1],
        tags: args.flag("--tags"),
        links: args.flag("--links"),
        body: args.flag("--body"),
    };
    let (id, path) = new::create(root, &entry)?;
    let path = root.join(path).display().to_string();
    let value = json!({"id": id, "path": path, "type": entry.kind, "title": entry.title});
    emit(args, value, || path.clone());
    Ok(())
}

fn joined(items: &[String], empty: &str) -> String {
    if items.is_empty() {
        empty.into()
    } else {
        items.join(", ")
    }
}

/// `kb tag` and `kb link` with `add` or `rm`.
fn change_list(root: &Path, args: &Args, command: &str, key: &str) -> Result<(), String> {
    let [id, action, values @ ..] = args.words.as_slice() else {
        unreachable!("checked by run()");
    };
    if values.is_empty() {
        repo::find(root, id).ok_or_else(|| format!("no entry with id '{id}'"))?;
        let what = if key == "tags" { "tag" } else { "target id" };
        return Err(format!(
            "`kb {command} {id} {action}` needs at least one {what}"
        ));
    }
    let (add, remove): (&[&str], &[&str]) = if *action == "add" {
        (values, &[])
    } else {
        (&[], values)
    };
    let (before, after) = modify::set_list(root, id, key, add, remove)?;
    let changed = before != after;
    let mut value = json!({"id": id, "changed": changed});
    value[key] = after.clone().into();
    let prefix = if changed { "" } else { "no change -- " };
    emit(args, value, || {
        format!("{prefix}{key} for {id}: {}", joined(&after, "(none)"))
    });
    Ok(())
}

/// The fzf pickers are not ported yet.
fn needs_id(command: &str) -> String {
    format!("`kb {command}` needs an entry id (install fzf and run from a terminal for a picker)")
}

fn cmd_tag(root: &Path, args: &Args) -> Result<(), String> {
    match args.words.as_slice() {
        [] => Err(needs_id("tag")),
        [id] => {
            let entry = repo::find(root, id).ok_or_else(|| format!("no entry with id '{id}'"))?;
            let tags = modify::list(&entry.fields, "tags");
            emit(args, json!({"id": id, "tags": tags}), || {
                joined(&tags, "(no tags)")
            });
            Ok(())
        }
        _ => change_list(root, args, "tag", "tags"),
    }
}

fn cmd_link(root: &Path, args: &Args) -> Result<(), String> {
    match args.words.len() {
        0 => Err(needs_id("link")),
        1 => cmd_links(root, args),
        _ => change_list(root, args, "link", "links"),
    }
}

fn cmd_links(root: &Path, args: &Args) -> Result<(), String> {
    let id = args.words[0];
    let (mut found, mut backlinks) = (None, Vec::new());
    for entry in repo::entries(root) {
        let links = modify::list(&entry.fields, "links");
        let own_id = entry.fields.get("id").and_then(Value::as_str);
        if links.iter().any(|link| link == id) {
            let title = entry.fields.get("title").cloned().unwrap_or(Value::Null);
            backlinks.push((
                own_id.unwrap_or("None").to_string(),
                title,
                entry.path.clone(),
            ));
        }
        if own_id == Some(id) {
            found = Some((links, entry.path));
        }
    }
    let (forward, path) = found.ok_or_else(|| format!("no entry with id '{id}'"))?;
    if args.json {
        let backlinks: Vec<Value> = backlinks
            .iter()
            .map(|(id, title, path)| json!({"id": id, "title": title, "path": path}))
            .collect();
        println!(
            "{}",
            json!({"id": id, "path": path, "forward": forward, "backlinks": backlinks})
        );
        return Ok(());
    }
    println!("{id}  ({path})\n\nforward links ({}):", forward.len());
    for link in &forward {
        println!("  -> {link}");
    }
    println!("\nbacklinks ({}):", backlinks.len());
    for (id, title, path) in &backlinks {
        println!("  <- {id}  {}  ({path})", title.as_str().unwrap_or("None"));
    }
    Ok(())
}

fn cmd_edit(root: &Path, args: &Args) -> Result<(), String> {
    let id = args.words[0];
    let body = args.flag("--body").unwrap_or_default();
    let (title, body) = modify::edit(root, id, body, args.flag("--expect-sha256"))?;
    emit(
        args,
        json!({"id": id, "title": title, "body": body}),
        || format!("saved {id}"),
    );
    Ok(())
}

fn cmd_mv(root: &Path, args: &Args) -> Result<(), String> {
    let id = args.words[0];
    let path = modify::move_entry(root, id, args.flag("--type"), args.flag("--title"))?;
    emit(args, json!({"id": id, "path": path}), || {
        format!("-> {path}")
    });
    Ok(())
}

fn cmd_rm(root: &Path, args: &Args) -> Result<(), String> {
    let id = args.words[0];
    let (path, cleared) = modify::delete(root, id, args.force)?;
    emit(
        args,
        json!({"id": id, "path": path, "backlinks_cleared": cleared}),
        || {
            let note = if cleared > 0 {
                format!(" ({cleared} backlink(s) cleaned up)")
            } else {
                String::new()
            };
            format!("deleted {path}{note}")
        },
    );
    Ok(())
}
