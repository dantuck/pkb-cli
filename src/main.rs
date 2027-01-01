//! `kb`, the Rust port (spec 0004). Commands move over from `pkb_cli/` one at a time.
mod admin;
mod agentfiles;
mod argcheck;
mod attach;
mod config;
mod editor;
mod folders;
mod frontmatter;
mod git;
mod health;
mod healthreport;
mod help;
mod inbox;
mod index;
mod interactive;
mod journal;
mod manage;
mod migrate;
mod modify;
mod new;
mod notifier;
mod picker;
mod projdocs;
mod project_cmd;
mod remind_cmd;
mod remind_push;
mod repo;
mod report;
mod runlog;
mod search;
mod semantic;
mod service;
mod service_cmd;
mod servicelog;
mod settings;
mod setup;
mod spec_cmd;
mod specs;
mod sync;
mod sync_cmd;
#[cfg(test)]
mod testdir;
mod todos;
mod triage;
mod update;
mod validate;
mod web;
mod web_api;
mod worker_deploy;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::new::{NewEntry, CORE_TYPES, OWN_TYPES};

/// The options that take no value.
pub const SWITCHES: [&str; 18] = [
    "--add",
    "--all",
    "--ask",
    "--check",
    "--force",
    "--full",
    "--no-append",
    "--guard",
    "--hook",
    "--keyword",
    "--link",
    "--no-install",
    "--no-open",
    "--plain",
    "--quiet",
    "--semantic",
    "--undo",
    "--yes",
];

/// A command's arguments: positionals, `--flag value` pairs, switches, `-m [text]` and `--json`.
struct Args<'a> {
    words: Vec<&'a str>,
    flags: Vec<(&'a str, &'a str)>,
    json: bool,
    switches: Vec<&'a str>,
    add: Option<&'a str>,
}

impl<'a> Args<'a> {
    /// The same `--json`, on other words: for what a picker goes on to do.
    fn with<'b>(&self, words: Vec<&'b str>) -> Args<'b> {
        Args {
            words,
            flags: Vec::new(),
            json: self.json,
            switches: Vec::new(),
            add: None,
        }
    }

    /// None if a flag is not in `known` or has no value.
    fn parse(args: &[&'a str], known: &[&str]) -> Option<Self> {
        let mut out = Args {
            words: Vec::new(),
            flags: Vec::new(),
            json: false,
            switches: Vec::new(),
            add: None,
        };
        let mut args = args.iter().copied().peekable();
        let todo = known.contains(&"-a");
        while let Some(arg) = args.next() {
            let arg = match arg {
                "-d" if todo => "--description",
                "-p" if todo => "--priority",
                "-t" if todo => "--type",
                "-l" if todo => "--labels",
                arg => arg,
            };
            if arg == "--" {
                out.words.extend(args.by_ref());
            } else if arg == "--json" {
                out.json = true;
            } else if SWITCHES.contains(&arg) && known.contains(&arg) {
                out.switches.push(arg);
            } else if matches!(arg, "-m" | "--add") && known.contains(&"-m")
                || matches!(arg, "-a" | "--add") && todo
            {
                // the text is optional: without it, an editor opens
                out.add = Some(
                    args.next_if(|next| !next.starts_with('-'))
                        .unwrap_or_default(),
                );
            } else if let Some(text) = arg
                .strip_prefix("--add=")
                .filter(|_| known.contains(&"-m") || todo)
            {
                out.add = Some(text);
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
    // asked before an update can replace the file
    let _ = update::exe();
    // held to the end, so that everything printed reaches a job's log
    let _logs = servicelog::attach();
    let Some((command, rest)) = args.split_first() else {
        return show(help::page("kb", &[]));
    };
    match *command {
        "help" | "-h" | "--help" if rest.is_empty() => return show(help::page("kb", &[])),
        "--version" => {
            println!("kb {}", env!("KB_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    // what follows `--` is an argument, and what follows `bd` is bd's, except a help flag right
    // after it
    let asks_help = if *command == "bd" {
        matches!(rest.first(), Some(&"-h" | &"--help"))
    } else {
        rest.iter()
            .take_while(|word| **word != "--")
            .any(|word| matches!(*word, "-h" | "--help"))
    };
    if let (true, Some(page)) = (asks_help, help::page(command, rest)) {
        return show(Some(page));
    }
    if !command.starts_with('-') && !command.starts_with("__") && help::page(command, &[]).is_none()
    {
        eprintln!("{}", help::unknown(command));
        return ExitCode::from(2);
    }
    let command = if *command == "open" { &"web" } else { command };
    let spelled = match argcheck::check(command, rest) {
        Ok(spelled) => spelled,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
    run(command, &spelled).unwrap_or_else(|| not_ported(&args))
}

fn show(page: Option<&str>) -> ExitCode {
    print!("{}", page.unwrap_or_default());
    ExitCode::SUCCESS
}

fn not_ported(args: &[&str]) -> ExitCode {
    // a command that needs an action, given none: say what the actions are
    if let (&[_], Some(page)) = (args, args.first().and_then(|c| help::page(c, &[]))) {
        eprint!("{page}");
        return ExitCode::from(2);
    }
    eprintln!(
        "error: `kb {}` isn't ported to the Rust kb yet, or its arguments are wrong",
        args.join(" ")
    );
    ExitCode::from(2)
}

/// None for a command, or arguments, this binary does not handle.
fn run(command: &str, rest: &[&str]) -> Option<ExitCode> {
    // everything after `bd` is for bd
    if command == "bd" {
        return Some(cmd_bd(rest));
    }
    let known: &[&str] = match command {
        "new" => &["--tags", "--links", "--body"],
        "edit" => &["--body", "--expect-sha256"],
        "mv" => &["--type", "--title"],
        "rm" => &["--force"],
        "attach" => &["--no-append"],
        "journal" => &["-m", "--tag", "--before", "--limit", "--plain"],
        "inbox" => &["--plain"],
        "index" => &["--full"],
        "search" => &[
            "--type",
            "--tag",
            "--all",
            "--plain",
            "--keyword",
            "--semantic",
            "--project",
        ],
        "recent" => &["--limit"],
        "todo" => &[
            "-a",
            "--all",
            "--plain",
            "--description",
            "--priority",
            "--type",
            "--labels",
            "--due",
        ],
        "folders" => &["--name", "--depth", "--add"],
        "remind" => remind_cmd::FLAGS,
        "update" => &["--check"],
        "setup" => &["--yes", "--no-install"],
        "web" => &["--port", "--no-open"],
        "service" | "sync-service" => service_cmd::flags(command),
        "spec" | "adr" => spec_cmd::FLAGS,
        "project" | "docs" | "agents" => project_cmd::FLAGS,
        _ => &[],
    };
    // what `kb sync` runs for each source
    if let ("__sync", [source]) = (command, rest) {
        let source = sync::SOURCES.iter().find(|known| *known == source)?;
        return Some(with_root(false, |root| {
            sync::run(root, source).map(|()| ExitCode::SUCCESS)
        }));
    }
    let args = Args::parse(rest, known)?;
    // these work without a data repo
    match (command, args.words.as_slice()) {
        ("todo", _) => return Some(todo_command(&args)),
        ("triage", []) => {
            return Some(with_root(args.json, |root| {
                Ok(triage::run(root, args.json))
            }))
        }
        ("remind", _) if !args.json => return remind_cmd::run(&args),
        ("web", []) if !args.json => {
            let port = match args.flag("--port") {
                Some(text) => text.parse().ok()?,
                None => 4173,
            };
            let open = !args.switches.contains(&"--no-open");
            return Some(with_root(false, |root| Ok(web::serve(root, port, open))));
        }
        ("doctor", []) if !args.json => return Some(health::doctor()),
        ("update", []) if !args.json => {
            let check = args.switches.contains(&"--check");
            return Some(ExitCode::from(update::run(check, false)));
        }
        ("migrate", []) if !args.json => return Some(migrate::run()),
        // run by `kb update` and `kb web`, not by people
        ("__update-deferred", []) => return Some(ExitCode::from(update::run(false, true))),
        ("__after-update", []) => {
            return Some(match update::after() {
                Ok(()) => ExitCode::SUCCESS,
                Err(why) => {
                    eprintln!("warning: {why}");
                    ExitCode::FAILURE
                }
            })
        }
        ("health", []) => {
            return Some(with_root(args.json, |root| {
                Ok(healthreport::run(root, args.json))
            }))
        }
        ("config", ["editor", value @ ..]) if value.len() <= 1 && !args.json => {
            return Some(admin::config(value.first().copied()))
        }
        ("config", ["channel", value @ ..]) if value.len() <= 1 && !args.json => {
            return Some(admin::channel(value.first().copied()))
        }
        ("secrets", []) if !args.json => return Some(admin::secrets()),
        ("setup", words) if !args.json && words.iter().all(|word| *word == "-y") => {
            let yes = !words.is_empty() || args.switches.contains(&"--yes");
            let done = setup::run(yes, args.switches.contains(&"--no-install"));
            return Some(done.unwrap_or_else(|error| failure(false, &error)));
        }
        ("service" | "sync-service", _) if !args.json => return service_cmd::run(command, &args),
        ("project" | "docs" | "agents", _) => {
            return project_cmd::run(command, &args).map(|done| report(args.json, done))
        }
        ("spec" | "adr", _) => {
            return spec_cmd::run(command, &args).map(|done| report(args.json, done))
        }
        ("folders", words) => {
            return folders_command(words, &args).map(|run| report(args.json, run()))
        }
        ("show", [id]) if id.contains(':') => {
            return Some(report(args.json, cmd_show_page(id, &args)))
        }
        _ => {}
    }
    let command: fn(&Path, &Args) -> Result<(), String> = match (command, args.words.as_slice()) {
        ("validate", []) if !args.json => {
            return Some(with_root(false, |root| Ok(cmd_validate(root))))
        }
        ("show", [_]) => cmd_show,
        ("new", [kind, _]) if CORE_TYPES.contains(kind) || *kind == "inbox" => cmd_new,
        ("mv", [_])
            if args
                .flag("--type")
                .is_none_or(|kind| CORE_TYPES.contains(&kind)) =>
        {
            cmd_mv
        }
        ("rm", [_]) => cmd_rm,
        ("attach", [_, _, ..]) => cmd_attach,
        ("tag", [] | [_] | [_, "add" | "rm", ..]) => cmd_tag,
        ("link", [] | [_] | [_, "add" | "rm", ..]) => cmd_link,
        ("links", [_]) => cmd_links,
        ("index", []) if !args.json => cmd_index,
        ("search", [_])
            if args
                .flag("--type")
                .is_none_or(|kind| OWN_TYPES.contains(&kind)) =>
        {
            return Some(search_command(&args))
        }
        ("recent", [])
            if args
                .flag("--limit")
                .is_none_or(|n| n.parse::<i64>().is_ok()) =>
        {
            cmd_recent
        }
        ("tags", []) => cmd_tags,
        ("sync", words) if !args.json && words.len() <= 1 => {
            let source = words.first().copied().unwrap_or("all");
            if source != "all" && !sync::SOURCES.contains(&source) {
                return None;
            }
            return Some(with_root(false, |root| sync_cmd::run(root, source)));
        }
        ("push", []) if !args.json => return Some(with_root(false, sync_cmd::push)),
        ("journal", [] | [_] | [_, _])
            if args
                .flag("--limit")
                .is_none_or(|n| n.parse::<i64>().is_ok()) =>
        {
            cmd_journal
        }
        ("inbox", [] | [_] | [_, "keep" | "redirect" | "discard"] | [_, "promote"]) => cmd_inbox,
        ("inbox", [_, "promote", kind]) if CORE_TYPES.contains(kind) => cmd_inbox,
        ("edit", [_]) if args.flag("--body").is_some() => cmd_edit,
        _ => return None,
    };
    Some(with_root(args.json, |root| {
        command(root, &args).map(|()| ExitCode::SUCCESS)
    }))
}

fn report(as_json: bool, result: Result<(), String>) -> ExitCode {
    result.map_or_else(|error| failure(as_json, &error), |()| ExitCode::SUCCESS)
}

fn failure(as_json: bool, error: &str) -> ExitCode {
    if as_json {
        eprintln!("{}", json!({"error": error}));
    } else {
        eprintln!("error: {error}");
    }
    ExitCode::FAILURE
}

/// Run `command` in the data repo, reporting its error the way `--json` asks.
fn with_root(as_json: bool, command: impl FnOnce(&Path) -> Result<ExitCode, String>) -> ExitCode {
    match root() {
        Ok(root) => command(&root).unwrap_or_else(|error| failure(as_json, &error)),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// One JSON line under `--json`, else the text.
fn emit(args: &Args, value: Value, text: impl FnOnce() -> String) {
    if args.json {
        println!("{value}");
    } else {
        println!("{}", text());
    }
}

pub fn root() -> Result<PathBuf, String> {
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
        tags: args
            .flag("--tags")
            .map_or_else(Vec::new, |list| list.split(',').collect()),
        links: args
            .flag("--links")
            .map_or_else(Vec::new, |list| list.split(',').collect()),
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

fn needs_id(command: &str) -> String {
    format!("`kb {command}` needs an entry id (run from a terminal for a picker)")
}

fn cmd_tag(root: &Path, args: &Args) -> Result<(), String> {
    tag_or_link(root, args, "tag", "tags")
}

fn cmd_link(root: &Path, args: &Args) -> Result<(), String> {
    tag_or_link(root, args, "link", "links")
}

/// What is left off the command line is picked, when there is someone to pick it.
fn tag_or_link(root: &Path, args: &Args, command: &str, key: &str) -> Result<(), String> {
    let picks = interactive::wanted(args);
    let picked;
    let (id, rest) = match args.words.split_first() {
        Some((id, rest)) => (*id, rest),
        None if !picks => return Err(needs_id(command)),
        None => match interactive::entry(root, command)? {
            Some(id) => {
                picked = id;
                (picked.as_str(), &[][..])
            }
            None => return Ok(()),
        },
    };
    let mut words = vec![id];
    words.extend(rest);
    match rest {
        [] if command == "link" => cmd_links(root, &args.with(words)),
        [] => {
            let entry = repo::find(root, id).ok_or_else(|| format!("no entry with id '{id}'"))?;
            let tags = modify::list(&entry.fields, "tags");
            emit(args, json!({"id": id, "tags": tags}), || {
                joined(&tags, "(no tags)")
            });
            Ok(())
        }
        [action] if picks => {
            let values = interactive::values(root, command, id, action)?;
            if values.is_empty() {
                return Ok(());
            }
            words.extend(values.iter().map(String::as_str));
            change_list(root, &args.with(words), command, key)
        }
        _ => change_list(root, &args.with(words), command, key),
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
    let (title, body) = modify::edit(root, id, None, Some(body), args.flag("--expect-sha256"))?;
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
    let (path, cleared) = modify::delete(root, id, args.switches.contains(&"--force"))?;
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

fn cmd_attach(root: &Path, args: &Args) -> Result<(), String> {
    let (id, files) = args.words.split_first().expect("an id and a file");
    let target = match *id {
        "today" => attach::Target::Day(chrono::Local::now().date_naive()),
        id => journal::parse_date(id).map_or(attach::Target::Id(id), attach::Target::Day),
    };
    let append = !args.switches.contains(&"--no-append");
    let (id, attached) = attach::attach(root, target, files, append)?;
    let files: Vec<Value> = attached
        .iter()
        .map(|file| json!({"path": file.path, "markdown": file.markdown}))
        .collect();
    emit(args, json!({"id": id, "files": files}), || {
        let links: Vec<&str> = attached.iter().map(|a| a.markdown.as_str()).collect();
        links.join("\n")
    });
    Ok(())
}

fn cmd_journal(root: &Path, args: &Args) -> Result<(), String> {
    let (date, month) = (args.words.first().copied(), args.words.get(1).copied());
    match date {
        Some("rollup") => return journal_rollup(root, args, month),
        Some("list") => return journal_list(root, args),
        _ => {}
    }
    if let Some(tag) = args.flag("--tag").filter(|tag| !tag.is_empty()) {
        return journal_by_tag(root, tag);
    }

    let today = chrono::Local::now().date_naive();
    let explicit = date.filter(|date| *date != "today");
    let day = match explicit {
        Some(text) => journal::parse_date(text)
            .ok_or_else(|| format!("invalid date '{text}' -- expected YYYY-MM-DD"))?,
        None => today,
    };

    match args.add {
        None if args.json => journal_show(root, day),
        None if explicit.is_none() && interactive::wanted(args) => interactive::journal(root),
        None => journal_open(root, day, explicit.is_none()),
        Some("") => journal_scratch(root, args, day),
        Some(text) if date.is_none() && journal::parse_date(text).is_some() => Err(format!(
            "`-m {text}` was parsed as the note text, not a date -- put the date first: `kb journal {text} -m ...`"
        )),
        Some(text) => journal_add(root, args, day, text),
    }
}

fn journal_add(root: &Path, args: &Args, day: chrono::NaiveDate, text: &str) -> Result<(), String> {
    match journal::append(root, day, text)? {
        None => emit(args, json!({"added": false}), || {
            "empty -- nothing added".into()
        }),
        Some((path, time)) => {
            let value = json!({"added": true, "date": day.to_string(), "path": path, "time": time});
            emit(args, value, || format!("added -> {path}"));
        }
    }
    Ok(())
}

/// `-m` with no text: write it in the editor, on a scratch file.
fn journal_scratch(root: &Path, args: &Args, day: chrono::NaiveDate) -> Result<(), String> {
    let command = editor::command_or_ask()
        .ok_or("no editor available -- set $EDITOR or run `kb config editor <cmd>`")?;
    let scratch = std::env::temp_dir().join(format!("kb-journal-{}.md", std::process::id()));
    let io = |error: std::io::Error| error.to_string();
    std::fs::File::create_new(&scratch).map_err(io)?;
    let text = editor::open(&command, &scratch).and_then(|code| match code {
        0 => repo::read_text(&scratch).map_err(io),
        _ => Err("editor exited with an error -- nothing added".into()),
    });
    let _ = std::fs::remove_file(&scratch);
    journal_add(root, args, day, &text?)
}

fn journal_show(root: &Path, day: chrono::NaiveDate) -> Result<(), String> {
    let path = journal::path(day);
    if !root.join(&path).exists() {
        println!("null");
        return Ok(());
    }
    let (fields, body) = modify::read(&root.join(&path))?;
    println!(
        "{}",
        json!({"id": fields.get("id"), "path": path, "frontmatter": fields, "body": body})
    );
    Ok(())
}

fn journal_open(root: &Path, day: chrono::NaiveDate, is_today: bool) -> Result<(), String> {
    let file = journal::ensure(root, day)?;
    if is_today {
        let earlier = journal::on_this_day(root, day);
        if !earlier.is_empty() {
            println!("on this day:");
            for (label, date) in earlier {
                println!("  {label:12} {date}  {}", journal::path(date));
            }
            println!();
        }
        let recent: Vec<_> = journal::entries(root)
            .into_iter()
            .take(6)
            .filter(|(date, _)| *date != day.to_string())
            .take(5)
            .collect();
        if !recent.is_empty() {
            println!("recent entries:");
            for (date, path) in recent {
                println!("  {date}  {path}");
            }
            println!();
        }
    }
    let Some(command) = editor::command_or_ask() else {
        eprintln!(
            "no editor available -- set $EDITOR or run `kb config editor <cmd>` -- {}",
            file.display()
        );
        return Ok(());
    };
    match editor::open(&command, &file)? {
        0 => Ok(()),
        code => std::process::exit(code),
    }
}

fn journal_list(root: &Path, args: &Args) -> Result<(), String> {
    let limit: i64 = args
        .flag("--limit")
        .and_then(|n| n.parse().ok())
        .unwrap_or(20);
    if limit < 1 {
        return Err("--limit must be at least 1".into());
    }
    let before = args.flag("--before");
    let found = journal::entries(root)
        .into_iter()
        .filter(|(date, _)| {
            journal::parse_date(date).is_some() && before.is_none_or(|b| date.as_str() < b)
        })
        .take(limit as usize);
    if !args.json {
        found.for_each(|(date, _)| println!("{date}"));
        return Ok(());
    }
    let mut out = Vec::new();
    for (date, path) in found {
        let (fields, body) = modify::read(&root.join(&path))?;
        out.push(json!({"date": date, "id": fields.get("id"), "path": path, "frontmatter": fields, "body": body}));
    }
    println!("{}", Value::Array(out));
    Ok(())
}

fn journal_by_tag(root: &Path, tag: &str) -> Result<(), String> {
    let mut found = false;
    for (date, path) in journal::entries(root) {
        let (fields, _) = modify::read(&root.join(&path))?;
        if modify::list(&fields, "tags").iter().any(|has| has == tag) {
            println!("{date}  {path}");
            found = true;
        }
    }
    if !found {
        println!("no journal entries tagged '{tag}'");
    }
    Ok(())
}

fn journal_rollup(root: &Path, args: &Args, month: Option<&str>) -> Result<(), String> {
    let done = journal::rollup(root, month)?;
    let path = done.path.display().to_string();
    let value = json!({"id": done.id, "path": path, "month": done.month, "entries": done.entries});
    emit(args, value, || path.clone());
    Ok(())
}

fn cmd_inbox(root: &Path, args: &Args) -> Result<(), String> {
    let Some((id, rest)) = args.words.split_first() else {
        return inbox_listing(root, args);
    };
    let Some((action, kind)) = rest.split_first() else {
        return Err(format!(
            "`kb inbox {id}` needs an action: promote <type> | keep | redirect | discard"
        ));
    };
    let item = inbox::find(root, id).ok_or_else(|| format!("no inbox item with id '{id}'"))?;
    let (value, text) = match (*action, kind.first()) {
        ("promote", Some(kind)) => inbox::promote(root, item, kind)?,
        ("promote", None) => {
            return Err(format!(
                "`kb inbox {id} promote` needs a Diataxis type: {}",
                CORE_TYPES.join(", ")
            ));
        }
        ("keep", _) => inbox::keep(root, item)?,
        ("redirect", _) => inbox::redirect(root, item)?,
        _ => inbox::discard(root, item)?,
    };
    emit(args, value, || text);
    Ok(())
}

fn inbox_listing(root: &Path, args: &Args) -> Result<(), String> {
    let items = inbox::items(root);
    if args.json {
        let items: Vec<Value> = items
            .iter()
            .map(|i| json!({"id": i.id, "name": i.name, "title": i.title, "age_days": i.age_days, "created": i.created}))
            .collect();
        println!("{}", Value::Array(items));
        return Ok(());
    }
    if items.is_empty() {
        println!("inbox is empty");
        return Ok(());
    }
    if interactive::wanted(args) {
        return interactive::inbox(root, &items);
    }
    for item in items {
        let age = item
            .age_days
            .map_or("?".to_string(), |days| days.to_string());
        println!("{age:>4}d  {:<30} {}", item.name, item.title);
    }
    Ok(())
}

fn cmd_index(root: &Path, args: &Args) -> Result<(), String> {
    let done = index::update_fetching(root, args.switches.contains(&"--full"))
        .map_err(|e| format!("index failed: {e}"))?;
    let embedded = match done.embedded {
        0 => String::new(),
        n => format!(", {n} embedded"),
    };
    println!(
        "index: {} added, {} updated, {} pruned, {} unchanged{embedded}",
        done.added, done.updated, done.pruned, done.unchanged
    );
    if let Some(why) = done.skipped {
        println!("semantic index skipped: {why}");
    }
    Ok(())
}

fn note_line(row: &search::Row) {
    let title = row.title.as_deref().unwrap_or("None");
    println!("[{:11}] {}  {title}\n    {}", row.kind, row.id, row.path);
}

fn search_command(args: &Args) -> ExitCode {
    let Some(project) = args.flag("--project") else {
        return with_root(args.json, |root| cmd_search(Some(root), args));
    };
    // a search of one project never touches the data repo
    let refused = if folders::get(project).is_none() {
        Some(format!(
            "no folder named '{project}' -- see `kb folders list`"
        ))
    } else {
        let needs_notes = args.flag("--tag").is_some() || args.switches.contains(&"--semantic");
        needs_notes
            .then(|| "--project searches pages by keyword; they have no tags or embeddings".into())
    };
    match refused {
        Some(error) => failure(args.json, &error),
        None => cmd_search(None, args).unwrap_or_else(|error| failure(args.json, &error)),
    }
}

fn cmd_search(root: Option<&Path>, args: &Args) -> Result<ExitCode, String> {
    let query = search::Query {
        text: args.words[0],
        kind: args.flag("--type"),
        tag: args.flag("--tag"),
        all: args.switches.contains(&"--all"),
        mode: match () {
            _ if args.switches.contains(&"--keyword") => search::Mode::Keyword,
            _ if args.switches.contains(&"--semantic") => search::Mode::Meaning,
            _ => search::Mode::Auto,
        },
    };
    // pages from added folders have no tags or vectors
    let tagged = query.tag.is_some_and(|tag| !tag.is_empty());
    let pages = match tagged || query.mode == search::Mode::Meaning {
        true => Vec::new(),
        false => folders::search(query.text, args.flag("--project"), query.kind),
    };
    let mut said = Vec::new();
    let notes = match root {
        Some(root) => search::search(root, &query, &mut said),
        None => Ok(Some(Vec::new())),
    };
    said.iter().for_each(|note| eprintln!("{note}"));
    let notes = notes?;
    if notes.is_none() {
        if pages.is_empty() {
            println!("no FTS index found. Run `kb index` first, or use ripgrep directly:");
            println!(
                "  rg --heading -n '{}' tutorials how-to reference explanation notes",
                query.text
            );
            return Ok(ExitCode::FAILURE);
        }
        eprintln!("no note index (run `kb index`) -- showing added folders' pages only");
    }
    let mut bodies = std::collections::HashMap::new();
    let page_rows = pages
        .into_iter()
        .map(|page| {
            bodies.insert(page.id.clone(), page.body);
            search::Row {
                id: page.id,
                title: Some(page.title),
                kind: page.kind.unwrap_or("doc").into(),
                path: page.file,
                updated: None,
            }
        })
        .collect();
    let found = folders::interleave(notes.unwrap_or_default(), page_rows);

    if found.is_empty() {
        println!("{}", if args.json { "[]" } else { "no results" });
    } else if args.json {
        if let Some(root) = root {
            bodies.extend(search::bodies(root, &found)?);
        }
        let rows: Vec<Value> = found
            .iter()
            .map(|row| {
                let excerpt = search::excerpt(bodies.get(&row.id).map_or("", String::as_str), query.text);
                let mut out = json!({"id": row.id, "title": row.title, "type": row.kind, "path": row.path,
                                     "excerpt": excerpt});
                if let Some((project, _)) = row.id.split_once(':') {
                    out["project"] = project.into();
                }
                out
            })
            .collect();
        println!("{}", Value::Array(rows));
    } else if interactive::wanted(args) {
        interactive::search(root, args, &found)?;
    } else {
        found.iter().for_each(note_line);
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_recent(root: &Path, args: &Args) -> Result<(), String> {
    let limit = args
        .flag("--limit")
        .and_then(|n| n.parse().ok())
        .unwrap_or(20);
    let found = search::recent(root, limit)?.ok_or("no index found -- run `kb index` first")?;
    if args.json {
        let bodies = search::bodies(root, &found)?;
        let rows: Vec<Value> = found
            .iter()
            .map(|row| {
                let excerpt = search::excerpt(bodies.get(&row.id).map_or("", String::as_str), "");
                json!({"id": row.id, "title": row.title, "type": row.kind, "path": row.path,
                       "updated": row.updated, "excerpt": excerpt})
            })
            .collect();
        println!("{}", Value::Array(rows));
    } else if found.is_empty() {
        println!("no notes yet");
    } else {
        found.iter().for_each(note_line);
    }
    Ok(())
}

fn cmd_tags(root: &Path, args: &Args) -> Result<(), String> {
    let tags: std::collections::BTreeSet<String> = repo::entries(root)
        .flat_map(|entry| modify::list(&entry.fields, "tags"))
        .collect();
    if args.json {
        println!("{}", json!(tags));
    } else {
        tags.iter().for_each(|tag| println!("{tag}"));
    }
    Ok(())
}

fn cmd_show_page(id: &str, args: &Args) -> Result<(), String> {
    let (name, rel) = id.split_once(':').unwrap_or((id, ""));
    let page = folders::get_page(name, rel)?;
    if args.json {
        println!(
            "{}",
            json!({"id": page.id, "project": page.project, "path": page.file, "title": page.title,
                              "type": page.kind, "body": page.body})
        );
    } else {
        print!("{}", page.body);
    }
    Ok(())
}

/// None if `words` is not a `kb folders` action this binary knows.
fn folders_command<'a>(
    words: &'a [&'a str],
    args: &'a Args,
) -> Option<impl FnOnce() -> Result<(), String> + 'a> {
    let depth = match args.flag("--depth") {
        Some(depth) => depth.parse().ok()?,
        None => folders::SCAN_DEPTH,
    };
    if !matches!(
        words,
        ["add", _]
            | ["rm", _]
            | ["list"]
            | ["pages", _]
            | ["scan", _]
            | ["ignore"]
            | ["ignore", _]
            | ["unignore", _]
    ) {
        return None;
    }
    Some(move || match words {
        ["add", path] => folders_add(path, args),
        ["rm", name] => {
            folders::remove(name)?;
            emit(args, json!({"removed": name}), || {
                format!("removed '{name}' (its files are untouched)")
            });
            Ok(())
        }
        ["list"] => {
            folders_list(args);
            Ok(())
        }
        ["pages", name] => folders_pages(name, args),
        ["scan", directory] => folders_scan(directory, depth, args),
        ["ignore"] => {
            let ignored = folders::ignored();
            let lines = ignored.join("\n");
            emit(args, json!(ignored), || {
                if lines.is_empty() {
                    "nothing ignored".into()
                } else {
                    lines
                }
            });
            Ok(())
        }
        ["ignore", target] => {
            let (path, removed) = folders::ignore(target)?;
            emit(
                args,
                json!({"ignored": path, "removed": removed}),
                || match &removed {
                    Some(name) => {
                        format!("ignoring {path} (removed '{name}'; its files are untouched)")
                    }
                    None => format!("ignoring {path}"),
                },
            );
            Ok(())
        }
        _ => {
            let path = folders::unignore(words[1])?;
            emit(args, json!({"unignored": path}), || {
                format!("no longer ignoring {path}")
            });
            Ok(())
        }
    })
}

fn folders_add(path: &str, args: &Args) -> Result<(), String> {
    let (folder, pages) =
        folders::add(path, args.flag("--name")).map_err(folders::AddError::message)?;
    let value = json!({"name": folder.name, "path": folder.path, "pages": pages});
    emit(args, value, || {
        format!("added '{}' ({pages} pages) -> {}", folder.name, folder.path)
    });
    Ok(())
}

fn folders_list(args: &Args) {
    let summaries = folders::summaries();
    let values: Vec<Value> = summaries
        .iter()
        .map(|(f, pages, missing)| json!({"name": f.name, "path": f.path, "pages": pages, "missing": missing}))
        .collect();
    emit(args, Value::Array(values), || {
        let lines: Vec<String> = summaries
            .iter()
            .map(|(f, pages, missing)| {
                let note = if *missing { "  (missing)" } else { "" };
                format!("{:<20} {pages:>4} pages  {}{note}", f.name, f.path)
            })
            .collect();
        match lines.is_empty() {
            true => "no folders added -- try `kb folders scan <dir>`".into(),
            false => lines.join("\n"),
        }
    });
}

fn folders_pages(name: &str, args: &Args) -> Result<(), String> {
    let (folder, pages) = folders::pages(name)?;
    let values: Vec<Value> = pages
        .iter()
        .map(|p| {
            json!({"id": p.id, "project": p.project, "path": p.path, "area": p.area, "type": p.kind,
                   "title": p.title, "file": p.file})
        })
        .collect();
    let value = json!({"name": folder.name, "path": folder.path, "pages": values});
    emit(args, value, || {
        let lines: Vec<String> = pages
            .iter()
            .map(|p| format!("{:<44} {}", p.id, p.title))
            .collect();
        match lines.is_empty() {
            true => "no pages".into(),
            false => lines.join("\n"),
        }
    });
    Ok(())
}

fn folders_scan(directory: &str, depth: usize, args: &Args) -> Result<(), String> {
    let scan = folders::scan(directory, depth)?;
    let add = args.switches.contains(&"--add");
    let (mut values, mut lines, mut waiting) = (Vec::new(), Vec::new(), false);
    for found in &scan.found {
        let mut added = found.added;
        let mut value = json!({"name": found.name, "path": found.path, "pages": found.pages, "types": found.types});
        let (mut new, mut error) = (false, None);
        if add && !added {
            match folders::add(&found.path, None) {
                Ok(_) => (new, added) = (true, true),
                Err(failed) => error = Some(failed.message()),
            }
        }
        value["added"] = added.into();
        if add {
            value["new"] = new.into();
        }
        let mark = match (new, added) {
            (true, _) => "new",
            (false, true) => "added",
            (false, false) => "",
        };
        let mut line = format!(
            "{mark:<5}  {:<20} {:>4} pages  {}",
            found.name, found.pages, found.path
        );
        if let Some(error) = error {
            line += &format!("\n       {error}");
            value["error"] = error.into();
        }
        waiting |= !added;
        lines.push(line);
        values.push(value);
    }
    if lines.is_empty() {
        lines.push(format!(
            "no docs/ folders with markdown under {}",
            scan.directory
        ));
    } else if waiting {
        lines.push(
            "\nadd one with `kb folders add <path> [--name NAME]`, or all with `--add`;\
             \nleave one out of future scans with `kb folders ignore <path>`"
                .into(),
        );
    }
    if !scan.ignored.is_empty() {
        lines.push(format!(
            "\nskipped {} ignored -- see `kb folders ignore`",
            scan.ignored.len()
        ));
    }
    let value = json!({"directory": scan.directory, "found": values, "ignored": scan.ignored});
    emit(args, value, || lines.join("\n"));
    Ok(())
}

const NO_BD: &str = "bd CLI not found -- install it (`brew install beads`)";

fn cmd_bd(rest: &[&str]) -> ExitCode {
    if !editor::which("bd") {
        eprintln!("{NO_BD}.");
        return ExitCode::FAILURE;
    }
    with_root(false, |root| {
        let status = std::process::Command::new("bd")
            .arg("-C")
            .arg(root)
            .args(rest)
            .status()
            .map_err(|error| error.to_string())?;
        Ok(exit_code(status.code()))
    })
}

fn exit_code(code: Option<i32>) -> ExitCode {
    ExitCode::from(code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1))
}

fn todo_command(args: &Args) -> ExitCode {
    if !editor::which("bd") {
        eprintln!("{NO_BD} to track TODOs. See `kb doctor`.");
        return ExitCode::FAILURE;
    }
    with_root(args.json, |root| {
        if !args.words.is_empty() {
            return Ok(todo_verb(root, args));
        }
        match args.add {
            Some(title) => todo_add(root, args, title),
            None => todo_list(root, args),
        }
    })
}

fn todo_verb(root: &Path, args: &Args) -> ExitCode {
    let done = match args.words.as_slice() {
        ["snooze", id, until] => todos::snooze(root, id, until).map(|()| {
            let value = json!({"action": "snooze", "id": id, "until": until});
            emit(args, value, || {
                format!("snoozed {id} until {until} -- it will come back and remind you then")
            });
        }),
        ["unsnooze", id] => todos::bd(root, &["undefer", id]).map(|output| {
            emit(args, json!({"action": "unsnooze", "id": id}), || output);
        }),
        ["due", id, when] => {
            let clear = matches!(*when, "none" | "clear");
            todos::set_due(root, id, if clear { "" } else { when }).map(|()| {
                let value = json!({"action": "due", "id": id, "due": (!clear).then_some(when)});
                emit(args, value, || match clear {
                    true => format!("{id}: due date cleared"),
                    false => format!("{id}: due {when}"),
                });
            })
        }
        _ => {
            let usage = "usage: kb todo snooze ID WHEN | kb todo unsnooze ID | kb todo due ID WHEN|none\n  \
                         WHEN: 30m, 2h, 3d, 1w, tomorrow, friday, 5pm, 2026-11-02";
            let _ = failure(args.json, usage);
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failure(args.json, &format!("{} failed: {error}", args.words[0])),
    }
}

fn todo_add(root: &Path, args: &Args, title: &str) -> Result<ExitCode, String> {
    if title.is_empty() {
        if args.json {
            return Err("`kb todo -a --json` needs a TITLE -- bd's interactive form can't be machine-driven".into());
        }
        // bd's own form asks for every field
        let status = std::process::Command::new("bd")
            .arg("-C")
            .arg(root)
            .arg("create-form")
            .status()
            .map_err(|error| error.to_string())?;
        return Ok(exit_code(status.code()));
    }
    let todo = todos::NewTodo {
        title,
        description: args.flag("--description"),
        priority: args.flag("--priority").unwrap_or("2"),
        kind: args.flag("--type").unwrap_or("task"),
        labels: args.flag("--labels"),
        due: args.flag("--due"),
        json: args.json,
    };
    let output =
        todos::create(root, &todo).map_err(|error| format!("bd create failed: {error}"))?;
    println!("{output}");
    Ok(ExitCode::SUCCESS)
}

fn todo_list(root: &Path, args: &Args) -> Result<ExitCode, String> {
    let all = args.switches.contains(&"--all");
    let mut issues = match todos::list(root, all) {
        Ok(issues) => issues,
        Err(error) => {
            // plain text even under --json, as in Python
            eprintln!("error: bd list failed: {error}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if !all {
        let now = todos::now();
        issues.retain(|issue| !todos::is_snoozed(issue, now));
    }
    if args.json {
        println!("{}", Value::Array(issues));
        return Ok(ExitCode::SUCCESS);
    }
    let Some(first) = issues.first() else {
        println!("{}", if all { "no todos" } else { "no open todos" });
        return Ok(ExitCode::SUCCESS);
    };
    if interactive::wanted(args) {
        return interactive::todo(root, args, &issues);
    }
    let text = |issue: &Value, key: &str| issue[key].as_str().unwrap_or_default().to_string();
    for issue in &issues {
        let status = text(issue, "status");
        let note = match all && !matches!(status.as_str(), "open" | "deferred") {
            true => format!(" [{status}]"),
            false => String::new(),
        };
        let (id, title) = (text(issue, "id"), text(issue, "title"));
        println!(
            "{id:<10} P{}  {title}{}{note}",
            issue["priority"],
            todos::due_suffix(issue)
        );
    }
    let id = text(first, "id");
    let hint = format!(
        "\nact on one: kb bd show {id}  |  kb bd close {id}  |  kb bd comment {id} \"...\"  |  kb todo snooze {id} 1h"
    );
    println!("{hint}");
    Ok(ExitCode::SUCCESS)
}
