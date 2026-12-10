//! `kb remind` on the command line.
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::{config, editor, notifier, remind_push, runlog, service, todos, worker_deploy, Args};

pub const FLAGS: &[&str] = &["--interval-minutes", "--repeat-hours", "--repo", "--ask"];

/// At most this many notifications at once; the rest are summed up in one.
const SHOWN: usize = 5;

/// Print a problem after anything already printed.
fn tell(ok: bool, message: &str) {
    match ok {
        true => println!("{message}"),
        false => eprintln!("{message}"),
    }
}

/// Print a result where it belongs; whether it was good news.
fn report(done: Result<String, String>) -> bool {
    let ok = done.is_ok();
    tell(ok, &done.unwrap_or_else(|message| message));
    ok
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
    let (action, rest) = match args.words.split_first() {
        Some((action, rest)) => (*action, rest),
        None => ("list", [].as_slice()),
    };
    let ask = args.switches.contains(&"--ask");
    if ask && !(action == "push" && rest.first() == Some(&"deploy")) {
        eprintln!("error: --ask only applies to `kb remind push deploy`");
        return Some(ExitCode::from(2));
    }
    Some(match action {
        "push" => push(rest, ask),
        "list" if rest.is_empty() => list(),
        "check" if rest.is_empty() => check(repeat),
        "test" if rest.is_empty() => {
            let mut ok = report(notifier::test());
            if remind_push::settings().is_some() {
                ok &= report(remind_push::send_test());
            }
            code(ok)
        }
        "install" | "uninstall" | "status" if rest.is_empty() => {
            timer(action, args.flag("--repo"), minutes)
        }
        _ => return None,
    })
}

/// A message printed as it is; `crate::failure` is for errors that need "error:" put first.
fn failed(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}

fn push(rest: &[&str], ask: bool) -> ExitCode {
    let (action, rest) = match rest.split_first() {
        Some((action, rest)) => (*action, rest),
        None => ("status", rest),
    };
    match action {
        "deploy" => worker_deploy::deploy(ask).map_or_else(|error| crate::failure(false, &error), |()| ExitCode::SUCCESS),
        "init" => match worker_deploy::init(rest.first().copied()) {
            Ok(dest) => {
                println!(
                    "copied the Worker to {}\nto put it live: `kb remind push deploy`, or by hand from \
                     https://github.com/dantuck/pkb-cli/blob/main/docs/how-to/get-phone-reminders.md",
                    dest.display()
                );
                ExitCode::SUCCESS
            }
            Err(error) => crate::failure(false, &error),
        },
        "status" => code(report(remind_push::status())),
        "off" => match remind_push::disable() {
            Ok(()) => {
                println!("phone reminders are off for kb (the Worker and your phone's subscription are untouched)");
                ExitCode::SUCCESS
            }
            Err(error) => crate::failure(false, &error),
        },
        "sync" => match data_repo().and_then(|root| Some((issues(&root)?, root))) {
            Some((issues, root)) => code(report(exchange(&root, issues))),
            None => ExitCode::FAILURE,
        },
        "devices" => devices(rest),
        "setup" => setup(rest.first().copied().unwrap_or_default()),
        other => failed(&format!(
            "error: unknown push action '{other}' -- use init, deploy, setup, sync, status, devices or off"
        )),
    }
}

fn setup(url: &str) -> ExitCode {
    if !remind_push::valid_url(url) {
        return failed("usage: kb remind push setup https://<your-worker>.workers.dev");
    }
    let token = std::env::var("KB_PUSH_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| {
            if std::io::stdin().is_terminal() {
                rpassword::prompt_password("sync token (the Worker's SYNC_TOKEN): ")
                    .unwrap_or_default()
            } else {
                worker_deploy::read_line()
            }
        });
    let token = token.trim();
    if token.is_empty() {
        return failed("error: no sync token given");
    }
    let payload = match remind_push::verify(url, token) {
        Ok(payload) => payload,
        Err(error) => return failed(&format!("error: {error}")),
    };
    if let Err(error) = remind_push::save_settings(url, token) {
        return failed(&format!("error: {error}"));
    }
    println!("saved -- `kb remind check` now mirrors due times to {url}");
    if payload["subscriptions"].as_u64().unwrap_or_default() == 0 {
        println!("next: open {url} on your phone and tap Enable notifications");
    }
    ExitCode::SUCCESS
}

/// List the phones that get alerts, or remove one.
fn devices(rest: &[&str]) -> ExitCode {
    let usage = |text: &str| {
        eprintln!("{text}");
        ExitCode::from(2)
    };
    if let Some((&"rm", ids)) = rest.split_first() {
        let id = match ids {
            [id] if id.bytes().all(|b| b.is_ascii_digit()) => id.parse().ok(),
            _ => None,
        };
        return match id {
            Some(id) => code(report(remind_push::remove_device(id))),
            None => usage("usage: kb remind push devices rm <id>"),
        };
    }
    if !rest.is_empty() {
        return usage("usage: kb remind push devices [rm <id>]");
    }
    let found = match remind_push::devices() {
        Ok(found) => found,
        Err(error) => return failed(&error),
    };
    if found.is_empty() {
        println!("no phones are subscribed");
    }
    for device in &found {
        let added =
            chrono::DateTime::from_timestamp(device["created_at"].as_i64().unwrap_or_default(), 0);
        let added = added
            .unwrap_or_default()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M");
        let label = Some(text(device, "label"))
            .filter(|label| !label.is_empty())
            .unwrap_or("(unnamed)");
        println!(
            "{:>3}  {label:<28} {:<26} added {added}",
            plain(&device["id"]),
            text(device, "service")
        );
    }
    if !found.is_empty() {
        println!("remove one with: kb remind push devices rm <id>");
    }
    ExitCode::SUCCESS
}

/// Do one close or snooze the phone asked for. The Worker is outside this machine's trust, so
/// the id must look like bd's (and not start with `-`, which bd would read as a flag).
fn apply(root: &Path, action: &Value) -> Result<(), String> {
    let short = |value: &Value, length| -> String {
        let text = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string);
        text.chars().take(length).collect()
    };
    let id = action["todo_id"].as_str().filter(|id| {
        let mut bytes = id.bytes();
        id.len() <= 64
            && bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    });
    let Some(id) = id else {
        return Err(format!(
            "ignored a request for an odd TODO id '{}'",
            short(&action["todo_id"], 40)
        ));
    };
    match (action["action"].as_str(), action["until"].as_i64()) {
        (Some("close"), _) => todos::bd(root, &["close", id]).map(drop),
        (Some("snooze"), Some(until)) => {
            let soonest = todos::now() + chrono::Duration::minutes(1);
            let until = chrono::DateTime::from_timestamp(until, 0).unwrap_or_default();
            let until = until
                .with_timezone(&chrono::Local)
                .fixed_offset()
                .max(soonest);
            todos::snooze(root, id, &until.format("%Y-%m-%dT%H:%M:%S%:z").to_string())
        }
        _ => Err(format!(
            "ignored an unknown request '{}' for {id}",
            short(&action["action"], 20)
        )),
    }
}

/// Do what the phone asked, then replace the Worker's reminders. Asking comes first: syncing
/// first would put a TODO the phone just closed back on its list.
fn exchange(root: &Path, mut issues: Vec<Value>) -> Result<String, String> {
    let asked = remind_push::actions().unwrap_or_else(|error| {
        eprintln!("warning: couldn't fetch the phone's requests: {error}");
        Vec::new()
    });
    if !asked.is_empty() {
        let mut done = Vec::new();
        for action in &asked {
            match apply(root, action) {
                Ok(()) => done.push(action),
                Err(error) => eprintln!(
                    "warning: phone request for {} failed: {error}",
                    plain(&action["todo_id"])
                ),
            }
        }
        remind_push::acknowledge(
            &asked
                .iter()
                .filter_map(|a| a["id"].as_i64())
                .collect::<Vec<_>>(),
        );
        if !done.is_empty() {
            for action in &done {
                println!(
                    "phone: {} {}",
                    text(action, "action"),
                    text(action, "todo_id")
                );
            }
            issues = todos::list(root, false).map_err(|error| {
                format!("applied the phone's requests but couldn't re-read TODOs: {error}")
            })?;
        }
    }
    remind_push::sync(&issues)
}

/// A JSON value as text, without quotes around a string.
fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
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
    // mirrored on every run, so the phone stays right even when nothing was announced here;
    // a failure there is recorded and does not fail the desktop reminders
    if remind_push::settings().is_some() {
        if let Err(message) = exchange(&root, issues.clone()) {
            eprintln!("warning: {message}");
            runlog::record(&root, "remind", false, &[message]);
            return ExitCode::SUCCESS;
        }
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
        "status" => {
            let scheduled = service::status(kind, &service::REMIND, "kb remind install");
            if remind_push::settings().is_some() {
                report(remind_push::status());
            }
            return code(scheduled);
        }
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
