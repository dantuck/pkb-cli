//! The routes behind the web app's Manage panel. Its tasks run this same `kb` and show what it
//! printed, so the page can't drift from the command line.
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};

use crate::web::{error, Reply, Request};
use crate::{config, editor, git, health, inbox, journal, notifier, service, sync, todos};

/// Tasks share the index, git and the machine's jobs, so one runs at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

struct Turn;

impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn ok(value: Value) -> Reply {
    Reply::Json(200, value)
}

/// Run `kb <args>` in the data repo and reply with what it printed and anything `extra` adds.
fn task(
    root: &Path,
    args: &[&str],
    extra: impl FnOnce() -> Option<(&'static str, Value)>,
) -> Reply {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Reply::Json(
            409,
            json!({"ok": false, "error": "another admin task is still running"}),
        );
    }
    let turn = Turn;
    let done = std::env::current_exe().and_then(|kb| {
        Command::new(kb)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::null())
            .output()
    });
    let output = match done {
        Ok(output) => output,
        Err(why) => return error(500, why.to_string()),
    };
    let mut payload = json!({
        "ok": output.status.success(),
        "output": String::from_utf8_lossy(&[output.stdout, output.stderr].concat()),
    });
    if let Some((key, value)) = extra() {
        payload[key] = value;
    }
    // free before the answer goes out, so that whoever reads it can start the next one
    drop(turn);
    ok(payload)
}

fn status(root: &Path) -> Reply {
    let (checked, todo) = health::checks(Some(root));
    let todo: Vec<String> = todo.iter().map(|todo| todo.line()).collect();
    let upstream = git::upstream(root);
    let open = editor::which("bd")
        .then(|| todos::list(root, false).ok())
        .flatten();
    ok(json!({
        "ok": checked,
        "needs_attention": !todo.is_empty(),
        "todo": todo,
        "inbox_count": inbox::items(root).len(),
        "todo_open_count": open.map(|issues| issues.len()),
        "push": {
            "is_git": root.join(".git").is_dir(),
            "upstream": upstream.as_ref().map(|u| u.name.clone()),
            "ahead": upstream.as_ref().map(|u| u.ahead),
            "behind": upstream.as_ref().map(|u| u.behind),
        },
        "version": env!("CARGO_PKG_VERSION"),
        "root": root.to_string_lossy(),
        "sources": sync::SOURCES,
        "busy": BUSY.load(Ordering::SeqCst),
    }))
}

fn editor_config() -> Reply {
    let saved = config::load()
        .get("editor")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let env = std::env::var("EDITOR").unwrap_or_default();
    let (editor, source) = match (env.is_empty(), saved.is_empty()) {
        (false, _) => (env, Some("env")),
        (true, false) => (saved.clone(), Some("saved")),
        (true, true) => (String::new(), None),
    };
    ok(json!({"editor": editor, "saved": saved, "source": source}))
}

/// Save the editor preference, or clear it when blank.
fn set_editor(request: &Request) -> Reply {
    let editor = request.body["editor"].as_str().unwrap_or_default().trim();
    if !editor.is_empty() && shlex::split(editor).is_none_or(|parts| parts.is_empty()) {
        return error(
            400,
            format!("'{editor}' doesn't look like a usable editor command"),
        );
    }
    let saved = config::lock().and_then(|_lock| {
        let mut saved = config::load();
        match editor {
            "" => saved.remove("editor"),
            editor => saved.insert("editor".into(), editor.into()),
        };
        config::save(saved)
    });
    match saved {
        Ok(()) => editor_config(),
        Err(why) => error(500, why),
    }
}

fn journal_months(root: &Path) -> Reply {
    let mut months: Vec<String> = journal::entries(root)
        .iter()
        .filter_map(|(date, _)| date.get(..7).map(String::from))
        .collect();
    months.dedup();
    ok(json!({ "months": months }))
}

/// `kb journal rollup [MONTH]`; no month means last month.
fn rollup(root: &Path, request: &Request) -> Reply {
    let month = request.body["month"].as_str().unwrap_or_default().trim();
    let shaped = month.len() == 7
        && month
            .char_indices()
            .all(|(i, c)| if i == 4 { c == '-' } else { c.is_ascii_digit() });
    if !month.is_empty() && !shaped {
        return error(400, "month must be YYYY-MM");
    }
    let mut args = vec!["journal", "rollup"];
    args.extend((!month.is_empty()).then_some(month));
    task(root, &args, || None)
}

fn sync_now(root: &Path, request: &Request) -> Reply {
    let source = request.body["source"].as_str().unwrap_or("all");
    match source {
        "all" => task(root, &["sync"], || None),
        known if sync::SOURCES.contains(&known) => task(root, &["sync", known], || None),
        other => error(400, format!("unknown source '{other}'")),
    }
}

fn job_state(kind: service::Kind, job: &service::Job) -> Value {
    let state = service::state(kind, job);
    json!({"installed": state.installed, "running": state.running, "detail": state.detail})
}

fn services() -> Reply {
    let Some(kind) = service::kind() else {
        return ok(json!({"supported": false, "kind": null}));
    };
    let mut sync_job = job_state(kind, &service::SYNC);
    if sync_job["installed"] == true {
        sync_job["interval_minutes"] = service::interval(kind, &service::SYNC).into();
    }
    let (web, remind) = (
        job_state(kind, &service::WEB),
        job_state(kind, &service::REMIND),
    );
    ok(
        json!({"supported": true, "kind": kind.name(), "web": web, "sync": sync_job, "remind": remind}),
    )
}

/// Minutes between runs, if what the page sent is a sensible number.
fn minutes(request: &Request, default: u64) -> Result<String, Reply> {
    let minutes = match &request.body["interval_minutes"] {
        Value::Null => Some(default),
        Value::String(text) => text.trim().parse().ok(),
        other => other.as_f64().map(|n| n as u64),
    };
    match minutes.filter(|n| (1..=10080).contains(n)) {
        Some(n) => Ok(n.to_string()),
        None => Err(error(400, "interval_minutes must be between 1 and 10080")),
    }
}

/// Run `kb <args>` in a second's time as a job of its own: removing the service kb web runs under
/// would take a child process down with it.
fn schedule(args: &[&str]) -> std::io::Result<()> {
    let kb = std::env::current_exe()?;
    let argv: Vec<&OsStr> = std::iter::once(kb.as_os_str())
        .chain(args.iter().map(OsStr::new))
        .collect();
    let wrapped = ["-c", "sleep 1; exec \"$@\"", "sh"];
    let submitted = if cfg!(target_os = "macos") {
        let since = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let label = format!("dev.pkb-cli.admin-{}-{since}", std::process::id());
        // a submitted job is kept alive: it has to remove itself once the command is done
        let once = "sleep 1; \"$@\"; exec launchctl remove \"$0\"";
        let mut command = Command::new("launchctl");
        command
            .args(["submit", "-l", &label, "--", "sh", "-c", once, &label])
            .args(&argv);
        command.output().is_ok_and(|out| out.status.success())
    } else {
        let mut command = Command::new("systemd-run");
        command
            .args(["--user", "--quiet", "--collect", "sh"])
            .args(wrapped)
            .args(&argv);
        command.output().is_ok_and(|out| out.status.success())
    };
    if !submitted {
        let mut command = Command::new("sh");
        command
            .args(wrapped)
            .args(&argv)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn()?;
    }
    Ok(())
}

fn service_action(root: &Path, request: &Request, name: &str, action: &str) -> Reply {
    if !matches!(name, "web" | "sync") || !matches!(action, "install" | "uninstall" | "refresh") {
        return error(404, format!("no such service action: {name} {action}"));
    }
    let Some(kind) = service::kind() else {
        return error(
            400,
            format!("services aren't supported on {}", std::env::consts::OS),
        );
    };
    if name == "web" {
        // a second one would fight this one for the port
        if action == "install" {
            return error(
                400,
                "run `kb service install` from a terminal -- this server is already running",
            );
        }
        if !service::state(kind, &service::WEB).installed {
            return error(400, "the web service isn't installed");
        }
        if action == "refresh" {
            return error(
                501,
                "refreshing the web service isn't ported to the Rust kb yet",
            );
        }
        return match schedule(&["service", "uninstall"]) {
            Ok(()) => ok(json!({"ok": true, "output": "", "restart_scheduled": true})),
            Err(why) => error(500, why.to_string()),
        };
    }
    match action {
        "refresh" => error(
            400,
            "scheduled sync has nothing to refresh -- reinstall it instead",
        ),
        "uninstall" => task(root, &["sync-service", "uninstall"], || None),
        _ => match minutes(request, 60) {
            Ok(every) => {
                let repo = root.to_string_lossy();
                let args = [
                    "sync-service",
                    "install",
                    "--interval-minutes",
                    &every,
                    "--repo",
                    &repo,
                ];
                task(root, &args, || None)
            }
            Err(reply) => reply,
        },
    }
}

fn reminders() -> Value {
    let Some(kind) = service::kind() else {
        return json!({"supported": false});
    };
    let (healthy, message) = match health::reminders() {
        Ok(message) => (true, message),
        Err(todo) => (false, todo.line()),
    };
    let mut info = job_state(kind, &service::REMIND);
    info["supported"] = true.into();
    info["kind"] = kind.name().into();
    info["healthy"] = healthy.into();
    info["message"] = message.into();
    let installed = info["installed"] == true;
    info["interval_minutes"] = installed
        .then(|| service::interval(kind, &service::REMIND))
        .flatten()
        .into();
    if let service::Kind::Launchd = kind {
        let authorization = notifier::authorization();
        info["notifier"] = json!({
            "app_built": notifier::built(),
            "terminal_notifier": notifier::installable(),
            "allowed": notifier::allowed(authorization.as_deref()),
            "authorization": authorization,
        });
    }
    info
}

fn reminders_action(root: &Path, request: &Request, action: &str) -> Reply {
    if !matches!(action, "install" | "uninstall" | "test" | "open-settings") {
        return error(404, format!("no such reminders action: {action}"));
    }
    let Some(kind) = service::kind() else {
        return error(
            400,
            format!("reminders aren't supported on {}", std::env::consts::OS),
        );
    };
    match action {
        "test" => {
            let (sent, message) = match notifier::test() {
                Ok(message) => (true, message),
                Err(message) => (false, message),
            };
            ok(json!({"ok": sent, "message": message, "reminders": reminders()}))
        }
        "open-settings" => match kind {
            service::Kind::Systemd => error(400, "System Settings only exists on macOS"),
            service::Kind::Launchd if notifier::open_settings() => ok(json!({"ok": true})),
            service::Kind::Launchd => error(502, "couldn't open System Settings"),
        },
        "uninstall" => task(root, &["remind", "uninstall"], || None),
        _ => match minutes(request, 5) {
            Ok(every) => {
                let repo = root.to_string_lossy();
                let args = [
                    "remind",
                    "install",
                    "--interval-minutes",
                    &every,
                    "--repo",
                    &repo,
                ];
                task(root, &args, || {
                    let allowed = !notifier::built()
                        || notifier::allowed(notifier::authorization().as_deref());
                    Some(("notifications_ok", allowed.into()))
                })
            }
            Err(reply) => reply,
        },
    }
}

/// None if this is not one of the Manage panel's routes.
pub fn answer(root: &Path, request: &Request) -> Option<Reply> {
    let parts: Vec<&str> = request.path.strip_prefix("/api/")?.split('/').collect();
    let full = request.body["full"] == true;
    Some(match (request.method.as_str(), parts.as_slice()) {
        ("GET", ["admin", "status"]) => status(root),
        ("POST", ["index"]) if full => task(root, &["index", "--full"], || None),
        ("POST", ["index"]) => task(root, &["index"], || None),
        ("POST", ["validate"]) => task(root, &["validate"], || None),
        ("POST", ["sync"]) => sync_now(root, request),
        ("GET", ["doctor"]) => task(root, &["doctor"], || None),
        ("GET", ["admin", "triage"]) => task(root, &["triage"], || None),
        ("GET", ["admin", "journal-months"]) => journal_months(root),
        ("POST", ["admin", "rollup"]) => rollup(root, request),
        ("POST", ["admin", "setup"]) => task(root, &["setup", "--yes"], || None),
        ("GET" | "POST", ["admin", "update"]) => {
            error(501, "updating isn't ported to the Rust kb yet")
        }
        ("GET", ["admin", "services"]) => services(),
        ("POST", ["admin", "services", name, action]) => {
            service_action(root, request, name, action)
        }
        ("GET", ["admin", "reminders"]) => ok(reminders()),
        ("POST", ["admin", "reminders", action]) => reminders_action(root, request, action),
        ("GET", ["admin", "config"]) => editor_config(),
        ("PATCH", ["admin", "config"]) => set_editor(request),
        _ => return None,
    })
}
