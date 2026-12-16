//! What each command offers to pick when a person runs it at a terminal.
use std::io::{IsTerminal, Write};
use std::path::Path;

use serde_json::Value;

use crate::{editor, inbox, journal, modify, picker, repo, search, todos, Args, CORE_TYPES};

/// Pickers need a person at both ends, and `--plain` asks for none.
pub fn wanted(args: &Args) -> bool {
    !args.switches.contains(&"--plain")
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

fn broke(error: std::io::Error) -> String {
    format!("the picker failed: {error}")
}

/// One line of `labels`, with a preview beside it; None if the person leaves.
fn one(
    prompt: &str,
    header: &str,
    labels: Vec<String>,
    preview: impl FnMut(usize) -> String,
) -> Result<Option<usize>, String> {
    let picked = picker::run(prompt, header, labels, false, preview).map_err(broke)?;
    Ok(picked.and_then(|picked| picked.lines.first().copied()))
}

fn menu<'a>(prompt: &str, header: &str, choices: &[&'a str]) -> Result<Option<&'a str>, String> {
    let labels = choices.iter().map(|choice| choice.to_string()).collect();
    Ok(one(prompt, header, labels, |_| String::new())?.map(|at| choices[at]))
}

/// A line typed in answer to `prompt`.
fn ask(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    std::io::stdout()
        .flush()
        .map_err(|error| error.to_string())?;
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    Ok(line.trim().to_string())
}

fn content(file: &Path) -> String {
    repo::read_text(file).unwrap_or_else(|error| error.to_string())
}

pub fn search(root: Option<&Path>, args: &Args, found: &[search::Row]) -> Result<(), String> {
    // an added folder's pages have absolute paths, which `join` keeps
    let file = |row: &search::Row| root.unwrap_or(Path::new("")).join(&row.path);
    let labels = found
        .iter()
        .map(|row| {
            format!(
                "{}  {}  {}",
                row.id,
                row.kind,
                row.title.as_deref().unwrap_or("None")
            )
        })
        .collect();
    let header = "enter: choose an action for this result";
    let Some(at) = one("search> ", header, labels, |at| content(&file(&found[at])))? else {
        return Ok(());
    };
    let (row, file) = (&found[at], file(&found[at]));
    let actions: &[&str] = match row.id.contains(':') {
        true => &["view", "edit", "cancel"],
        false => &["view", "edit", "links", "cancel"],
    };
    let header = format!(
        "{} -- choose an action",
        row.title.as_deref().unwrap_or("None")
    );
    match menu(&format!("{}> ", row.id), &header, actions)? {
        Some("view") => {
            let text = std::fs::read(&file).map_err(|error| error.to_string())?;
            std::io::stdout()
                .write_all(&text)
                .map_err(|error| error.to_string())?;
        }
        Some("edit") => match editor::command_or_ask() {
            None => eprintln!(
                "no editor available -- set $EDITOR or run `kb config editor <cmd>` -- {}",
                file.display()
            ),
            Some(command) => {
                if let Err(error) = editor::open(&command, &file) {
                    eprintln!("error: {error}");
                }
            }
        },
        Some("links") => {
            if let Some(root) = root {
                crate::cmd_links(root, &args.with(vec![&row.id]))?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn journal(root: &Path) -> Result<(), String> {
    let today = chrono::Local::now().date_naive();
    let mut entries = journal::entries(root);
    if !entries.iter().any(|(date, _)| *date == today.to_string()) {
        entries.insert(0, (today.to_string(), journal::path(today)));
    }
    let on_this_day = journal::on_this_day(root, today)
        .into_iter()
        .map(|(label, date)| (date.to_string(), label.to_string(), journal::path(date)));
    let all: Vec<(String, String, String)> = on_this_day
        .chain(entries.into_iter().map(|(date, path)| {
            let tag = if root.join(&path).exists() { "" } else { "new" };
            (date, tag.to_string(), path)
        }))
        .collect();
    let labels = all
        .iter()
        .map(|(date, tag, _)| format!("{date}  {tag}"))
        .collect();
    let preview = |at: usize| match repo::read_text(&root.join(&all[at].2)) {
        Ok(text) => text,
        Err(_) => "(no entry yet)".into(),
    };
    let header = "enter: open this entry (created if new)";
    let Some(at) = one("journal> ", header, labels, preview)? else {
        return Ok(());
    };
    let day =
        journal::parse_date(&all[at].0).ok_or_else(|| format!("invalid date '{}'", all[at].0))?;
    crate::journal_open(root, day, false)
}

pub fn inbox(root: &Path, items: &[inbox::Item]) -> Result<(), String> {
    let age = |item: &inbox::Item| {
        item.age_days
            .map_or("?".to_string(), |days| days.to_string())
    };
    let labels = items
        .iter()
        .map(|item| format!("{}  {}d  {}", item.name, age(item), item.title))
        .collect();
    let preview = |at: usize| content(&root.join("inbox").join(&items[at].name));
    let header = "enter: promote / keep / redirect / discard this item";
    let Some(at) = one("inbox> ", header, labels, preview)? else {
        return Ok(());
    };
    let name = items[at].name.clone();
    let header = format!(
        "{} -- promote/keep/redirect/discard/cancel",
        items[at].title
    );
    let choice = menu(
        &format!("{name}> "),
        &header,
        &["promote", "keep", "redirect", "discard", "cancel"],
    )?;
    let kind = match choice {
        Some("promote") => match menu("type> ", "promote to which Diataxis type?", &CORE_TYPES)? {
            Some(kind) => Some(kind),
            None => return Ok(()),
        },
        _ => None,
    };
    let item = inbox::open(root, &name).ok_or_else(|| format!("can't read inbox/{name}"))?;
    let (_, text) = match (choice, kind) {
        (Some("promote"), Some(kind)) => inbox::promote(root, item, kind)?,
        (Some("keep"), _) => inbox::keep(root, item)?,
        (Some("redirect"), _) => inbox::redirect(root, item)?,
        (Some("discard"), _) => inbox::discard(root, item)?,
        _ => return Ok(()),
    };
    println!("{text}");
    Ok(())
}

pub fn todo(root: &Path, args: &Args, issues: &[Value]) -> Result<std::process::ExitCode, String> {
    let text = |issue: &Value, key: &str| issue[key].as_str().unwrap_or_default().to_string();
    let labels = issues
        .iter()
        .map(|issue| {
            let status = text(issue, "status");
            let note = match status.as_str() {
                "open" | "deferred" => String::new(),
                _ => format!(" [{status}]"),
            };
            let (id, title) = (text(issue, "id"), text(issue, "title"));
            format!(
                "{id}  P{}  {title}{}{note}",
                issue["priority"],
                todos::due_suffix(issue)
            )
        })
        .collect();
    let preview = |at: usize| {
        todos::bd(root, &["show", &text(&issues[at], "id")]).unwrap_or_else(|error| error)
    };
    let done = Ok(std::process::ExitCode::SUCCESS);
    let Some(at) = one(
        "todo> ",
        "enter: choose an action for this item",
        labels,
        preview,
    )?
    else {
        return done;
    };
    let (id, status) = (text(&issues[at], "id"), text(&issues[at], "status"));
    let actions: &[&str] = match status.as_str() {
        "closed" => &["show", "reopen", "comment", "delete", "cancel"],
        _ => &[
            "show", "close", "snooze", "set due", "comment", "delete", "cancel",
        ],
    };
    let header = format!("{} -- choose an action", text(&issues[at], "title"));
    // bd writes straight to the terminal
    let bd = |words: &[&str]| {
        std::process::Command::new("bd")
            .arg("-C")
            .arg(root)
            .args(words)
            .status()
            .map_err(|error| error.to_string())
    };
    match menu(&format!("{id}> "), &header, actions)? {
        Some(action @ ("show" | "close" | "reopen")) => {
            bd(&[action, &id])?;
        }
        Some(action @ ("snooze" | "set due")) => {
            let when = ask(&format!(
                "{action} {id} until (30m, 2h, tomorrow, friday, 5pm, ...): "
            ))?;
            if !when.is_empty() {
                let verb = if action == "snooze" { "snooze" } else { "due" };
                // it reports a failure itself; the picker still leaves with success, as Python's does
                let _ = crate::todo_verb(root, &args.with(vec![verb, &id, &when]));
            }
        }
        Some("comment") => {
            let comment = ask(&format!("comment on {id}: "))?;
            if !comment.is_empty() {
                bd(&["comment", &id, &comment])?;
            }
        }
        Some("delete") => {
            if ask(&format!("type '{id}' to confirm delete: "))? == id {
                bd(&["delete", &id, "--force"])?;
            } else {
                eprintln!("confirmation didn't match -- delete aborted");
            }
        }
        _ => {}
    }
    done
}

struct Entry {
    id: String,
    label: String,
    path: String,
}

fn entries(root: &Path) -> Vec<Entry> {
    let mut found: Vec<Entry> = repo::entries(root)
        .filter_map(|entry| {
            let text = |key: &str| {
                entry
                    .fields
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            };
            let id = text("id").to_string();
            let label = format!("{id}  {}  {}", text("type"), text("title"));
            (!id.is_empty()).then(|| Entry {
                id,
                label,
                path: entry.path.clone(),
            })
        })
        .collect();
    found.sort_by(|a, b| b.id.cmp(&a.id));
    found
}

/// The ids of the entries picked from `offered`; empty if the person leaves.
fn pick(
    root: &Path,
    prompt: &str,
    header: &str,
    offered: &[Entry],
    multi: bool,
) -> Result<Vec<String>, String> {
    if offered.is_empty() {
        return Ok(Vec::new());
    }
    let labels = offered.iter().map(|entry| entry.label.clone()).collect();
    let preview = |at: usize| content(&root.join(&offered[at].path));
    let picked = picker::run(prompt, header, labels, multi, preview).map_err(broke)?;
    let lines = picked.map(|picked| picked.lines).unwrap_or_default();
    Ok(lines.into_iter().map(|at| offered[at].id.clone()).collect())
}

/// An entry to act on, for `kb tag` and `kb link` run without an id.
pub fn entry(root: &Path, command: &str) -> Result<Option<String>, String> {
    let header = format!("select an entry to {command}");
    let picked = pick(
        root,
        &format!("{command}> "),
        &header,
        &entries(root),
        false,
    )?;
    Ok(picked.into_iter().next())
}

/// Tags marked from those in use, or typed as `new,ones`.
fn new_tags(root: &Path) -> Result<Vec<String>, String> {
    let used: std::collections::BTreeSet<String> = repo::entries(root)
        .flat_map(|entry| modify::list(&entry.fields, "tags"))
        .collect();
    let used: Vec<String> = used.into_iter().collect();
    let header = "tab: multi-select existing tags -- or type new ones (comma-separated) and enter";
    let picked =
        picker::run("add tag> ", header, used.clone(), true, |_| String::new()).map_err(broke)?;
    let Some(picked) = picked else {
        return Ok(Vec::new());
    };
    if !picked.lines.is_empty() {
        return Ok(picked
            .lines
            .into_iter()
            .map(|at| used[at].clone())
            .collect());
    }
    let typed = picked
        .query
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty());
    Ok(typed.map(String::from).collect())
}

/// The tags or targets for `kb tag|link ID add|rm` given none; empty if the person leaves.
pub fn values(root: &Path, command: &str, id: &str, action: &str) -> Result<Vec<String>, String> {
    let (key, what) = if command == "tag" {
        ("tags", "tag")
    } else {
        ("links", "link")
    };
    let entry = repo::find(root, id).ok_or_else(|| format!("no entry with id '{id}'"))?;
    let has = modify::list(&entry.fields, key);
    if action == "rm" {
        if has.is_empty() {
            println!("no {key} to remove on {id}");
            return Ok(Vec::new());
        }
        let header = format!("tab: multi-select {key} to remove");
        let picked = picker::run(&format!("rm {what}> "), &header, has.clone(), true, |_| {
            String::new()
        })
        .map_err(broke)?;
        let lines = picked.map(|picked| picked.lines).unwrap_or_default();
        return Ok(lines.into_iter().map(|at| has[at].clone()).collect());
    }
    if command == "tag" {
        return new_tags(root);
    }
    let offered: Vec<Entry> = entries(root)
        .into_iter()
        .filter(|entry| entry.id != id && !has.contains(&entry.id))
        .collect();
    pick(
        root,
        "add link> ",
        "tab: multi-select entries to link to",
        &offered,
        true,
    )
}
