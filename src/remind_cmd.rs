//! `kb remind` on the command line. The phone push is not ported yet.
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::{config, editor, notifier, runlog, service, todos, Args};

pub const FLAGS: &[&str] = &["--interval-minutes", "--repeat-hours", "--repo"];

/// At most this many notifications at once; the rest are summed up in one.
const SHOWN: usize = 5;

/// Whether TODOs are mirrored to a phone. Doing the rest without that would drop it silently.
fn phone() -> bool {
    let saved = config::load();
    let set = |variable: &str, key: &str| {
        let env = std::env::var(variable).ok().filter(|v| !v.is_empty());
        env.is_some()
            || saved
                .get("push")
                .and_then(|push| push[key].as_str())
                .is_some_and(|v| !v.is_empty())
    };
    set("KB_PUSH_URL", "url") && set("KB_PUSH_TOKEN", "sync_token")
}

/// Print a problem after anything already printed.
fn tell(ok: bool, message: &str) {
    match ok {
        true => println!("{message}"),
        false => eprintln!("{message}"),
    }
}

/// None if `args` is not something this binary does.
pub fn run(args: &Args) -> Option<ExitCode> {
    let minutes: u32 = match args.flag("--interval-minutes") {
        Some(text) => text.parse().ok()?,
        None => 5,
    };
    let repeat: f64 = match args.flag("--repeat-hours") {
        Some(text) => text.parse().ok()?,
        None => 4.0,
    };
    let action = match args.words.as_slice() {
        [] => "list",
        [action] => action,
        _ => return None,
    };
    Some(match action {
        "list" => list(),
        "check" if !phone() => check(repeat),
        "test" if !phone() => {
            let done = notifier::test();
            let ok = done.is_ok();
            tell(ok, &done.unwrap_or_else(|message| message));
            code(ok)
        }
        "status" if phone() => return None,
        "install" | "uninstall" | "status" => timer(action, args.flag("--repo"), minutes),
        _ => return None,
    })
}

fn code(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn data_repo() -> Option<PathBuf> {
    crate::root().map_err(|error| eprintln!("{error}")).ok()
}

/// The open TODOs, or None after saying why not.
fn issues(root: &Path) -> Option<Vec<Value>> {
    if !editor::which("bd") {
        eprintln!("{} to track TODOs. See `kb doctor`.", crate::NO_BD);
        return None;
    }
    todos::list(root, false)
        .map_err(|error| eprintln!("error: bd list failed: {error}"))
        .ok()
}

fn text<'a>(issue: &'a Value, key: &str) -> &'a str {
    issue[key].as_str().unwrap_or_default()
}

fn list() -> ExitCode {
    let Some(issues) = data_repo().and_then(|root| issues(&root)) else {
        return ExitCode::FAILURE;
    };
    let due = todos::due(&issues, todos::now());
    let Some(first) = due.first() else {
        println!("nothing due");
        return ExitCode::SUCCESS;
    };
    for issue in &due {
        let (id, title) = (text(issue, "id"), text(issue, "title"));
        println!(
            "{id:<10} P{}  {title}{}",
            issue["priority"],
            todos::due_suffix(issue)
        );
    }
    let id = text(first, "id");
    println!("\nsnooze: kb todo snooze {id} 1h  |  done: kb bd close {id}");
    ExitCode::SUCCESS
}

/// Run on a timer: announce what has come due.
fn check(repeat_hours: f64) -> ExitCode {
    let Some(root) = data_repo() else {
        return ExitCode::FAILURE;
    };
    let Some(issues) = issues(&root) else {
        runlog::record(
            &root,
            "remind",
            false,
            &["could not read the TODOs from bd".to_string()],
        );
        return ExitCode::FAILURE;
    };
    let now = todos::now();
    let mut state = todos::reminded_state();
    let pending = todos::to_send(&issues, &state, repeat_hours, now);
    let stamp = now.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
    for (n, issue) in pending.iter().enumerate() {
        let (id, title) = (text(issue, "id"), text(issue, "title"));
        if n < SHOWN {
            let label = todos::format_due(issue, now);
            println!("{id}  {title}  ({label})");
            let message = format!("{title}  --  kb todo snooze {id} 1h");
            notifier::post(&format!("TODO {label}"), &message, None, true);
        }
        state.insert(id.to_string(), stamp.clone().into());
    }
    if pending.len() > SHOWN {
        // one summary instead of a wall of notifications
        let more = format!(
            "and {} more -- run `kb remind` to see them",
            pending.len() - SHOWN
        );
        notifier::post("kb: more TODOs due", &more, None, true);
    }
    if !pending.is_empty() {
        todos::save_reminded(state);
    }
    runlog::record(&root, "remind", true, &[]);
    ExitCode::SUCCESS
}

fn timer(action: &str, repo: Option<&str>, minutes: u32) -> ExitCode {
    let Some(kind) = service::kind() else {
        eprintln!(
            "error: `kb remind {action}` isn't supported on {} -- only macOS (launchd) and Linux \
             (systemd --user). Run `kb remind check` from your own scheduler instead.",
            std::env::consts::OS
        );
        return ExitCode::FAILURE;
    };
    let done = match action {
        "status" => return code(service::status(kind, &service::REMIND, "kb remind install")),
        "uninstall" => service::uninstall(kind, &service::REMIND).map(|()| {
            let app = notifier::app_path();
            if cfg!(target_os = "macos") && app.is_dir() && std::fs::remove_dir_all(&app).is_ok() {
                println!("removed {}", app.display());
            }
        }),
        _ => match watched(repo) {
            Ok(root) => {
                service::install(kind, &service::REMIND, &root, &["remind", "check"], minutes).map(
                    |()| {
                        let (ok, message) = notifier::finish_install();
                        tell(ok, &message);
                    },
                )
            }
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        },
    };
    done.map_or_else(
        |error| crate::failure(false, &error),
        |()| ExitCode::SUCCESS,
    )
}

/// The data repo a job should watch: `--repo`, else the one kb would use here.
fn watched(repo: Option<&str>) -> Result<PathBuf, String> {
    let Some(repo) = repo.filter(|repo| !repo.is_empty()) else {
        return crate::root().map_err(|_| {
            "error: no pkb data repo found -- pass --repo DIR, or cd into one first (see `kb setup`)".into()
        });
    };
    let expanded = match repo.strip_prefix("~/") {
        Some(rest) => config::home().join(rest),
        None => PathBuf::from(repo),
    };
    let root = std::path::absolute(expanded).map_err(|error| error.to_string())?;
    match root.is_dir() {
        true => Ok(root),
        false => Err(format!("error: --repo {} does not exist", root.display())),
    }
}
