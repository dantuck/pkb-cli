//! kb's per-user background jobs: launchd on macOS, systemd --user on Linux.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use crate::config;

#[derive(Clone, Copy)]
pub enum Kind {
    Launchd,
    Systemd,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Launchd => "launchd",
            Kind::Systemd => "systemd",
        }
    }
}

pub fn kind() -> Option<Kind> {
    if cfg!(target_os = "macos") {
        Some(Kind::Launchd)
    } else if cfg!(target_os = "linux") {
        Some(Kind::Systemd)
    } else {
        None
    }
}

/// A job kb runs on a timer.
pub struct Job {
    label: &'static str,
    unit: &'static str,
    /// None for a job that stays running
    timer: Option<&'static str>,
    log: &'static str,
    description: &'static str,
}

pub const REMIND: Job = Job {
    label: "dev.pkb-cli.remind",
    unit: "kb-remind.service",
    timer: Some("kb-remind.timer"),
    log: "kb-remind",
    description: "kb remind -- notify about due TODOs",
};

pub const SYNC: Job = Job {
    label: "dev.pkb-cli.sync",
    unit: "kb-sync.service",
    timer: Some("kb-sync.timer"),
    log: "kb-sync",
    description: "kb sync -- pull in pkb-cli sync sources",
};

pub const WEB: Job = Job {
    label: "dev.pkb-cli.web",
    unit: "kb-web.service",
    timer: None,
    log: "kb-web",
    description: "kb web -- pkb-cli local web UI",
};

/// PATH for a job: launchd and systemd give little, so add where Homebrew and local tools live.
const PATH: &str =
    "/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/local/sbin:/bin:/usr/bin";

fn agent(job: &Job) -> PathBuf {
    config::home()
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", job.label))
}

fn units() -> PathBuf {
    config::home().join(".config/systemd/user")
}

fn call(program: &str, args: &[&str]) -> Option<Output> {
    Command::new(program).args(args).output().ok()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_string()
}

fn domain() -> String {
    let uid = call("id", &["-u"]).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    format!("gui/{}", uid.unwrap_or_default())
}

fn bootout(job: &Job) {
    call(
        "launchctl",
        &["bootout", &format!("{}/{}", domain(), job.label)],
    );
}

/// (Re)load a plist, so that installing again picks up changes.
fn load(job: &Job, plist: &Path) -> Result<(), String> {
    bootout(job);
    let mut why = String::new();
    // bootout returns before the old job is gone, so the first attempts can fail
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        let output = call(
            "launchctl",
            &["bootstrap", &domain(), &plist.to_string_lossy()],
        );
        match output {
            Some(output) if output.status.success() => return Ok(()),
            Some(output) => why = stderr(&output),
            None => why = "launchctl not found".into(),
        }
    }
    Err(format!("launchctl bootstrap failed: {why}"))
}

/// Why a user's timers would stop at logout, if they would.
fn linger_note() -> Option<String> {
    let user = std::env::var("USER").unwrap_or_default();
    let output = call("loginctl", &["show-user", &user, "-p", "Linger"])?;
    let off =
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("Linger=no");
    off.then(|| {
        format!(
            "  note: enable lingering so this survives logout/reboot without an active session: \
                 loginctl enable-linger {user}"
        )
    })
}

/// Run `kb <args>` from the data repo at `root`: every so many minutes, or with no `every`,
/// from login and for as long as it will stay up.
pub fn install(
    kind: Kind,
    job: &Job,
    root: &Path,
    args: &[&str],
    every: Option<u32>,
) -> Result<String, String> {
    let io = |error: std::io::Error| error.to_string();
    let kb = this_kb()?;
    let command: Vec<&str> = std::iter::once(kb.as_str())
        .chain(args.iter().copied())
        .collect();
    let (shown, repo) = (args.join(" "), root.display());
    let mut done = Vec::new();
    match kind {
        Kind::Launchd => {
            let logs = config::home().join("Library/Logs");
            std::fs::create_dir_all(&logs).map_err(io)?;
            let path = agent(job);
            std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(io)?;
            let log = |suffix: &str| {
                logs.join(format!("{}{suffix}", job.log))
                    .to_string_lossy()
                    .into_owned()
            };
            let mut plist = plist::Dictionary::new();
            plist.insert("Label".into(), job.label.into());
            let arguments = command.iter().map(|arg| plist::Value::from(*arg)).collect();
            plist.insert("ProgramArguments".into(), plist::Value::Array(arguments));
            plist.insert(
                "WorkingDirectory".into(),
                root.to_string_lossy().into_owned().into(),
            );
            match every {
                Some(minutes) => {
                    plist.insert("StartInterval".into(), (u64::from(minutes) * 60).into());
                }
                None => {
                    plist.insert("RunAtLoad".into(), true.into());
                    plist.insert("KeepAlive".into(), true.into());
                }
            }
            plist.insert("StandardOutPath".into(), log(".log").into());
            plist.insert("StandardErrorPath".into(), log(".err.log").into());
            let environment = plist::Dictionary::from_iter([("PATH", PATH)]);
            plist.insert("EnvironmentVariables".into(), environment.into());
            plist.sort_keys();
            plist::Value::Dictionary(plist)
                .to_file_xml(&path)
                .map_err(|error| error.to_string())?;
            load(job, &path)?;
            let what = match every {
                Some(minutes) => format!("`kb {shown}` every {minutes}m"),
                None => url(args),
            };
            done.push(format!("installed and started {} -> {what}", job.label));
            done.push(format!(
                "  repo:  {repo}\n  plist: {}\n  logs:  {}",
                path.display(),
                log(".log")
            ));
        }
        Kind::Systemd if every.is_none() => {
            let unit = units().join(job.unit);
            std::fs::create_dir_all(units()).map_err(io)?;
            let exec =
                shlex::try_join(command.iter().copied()).map_err(|error| error.to_string())?;
            let text = format!(
                "[Unit]\nDescription={}\n\n[Service]\nExecStart={exec}\nWorkingDirectory={repo}\n\
                 Environment=\"PATH={PATH}\"\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
                job.description
            );
            std::fs::write(&unit, text).map_err(io)?;
            enable(job.unit)?;
            done.push(format!(
                "installed and started {} -> {}",
                job.unit,
                url(args)
            ));
            done.push(format!("  repo: {repo}\n  unit: {}", unit.display()));
            done.push(format!("  logs: journalctl --user -u {} -f", job.unit));
            done.extend(linger_note());
        }
        Kind::Systemd => {
            let timer_unit = job.timer.ok_or("not a timed job")?;
            let minutes = every.unwrap_or_default();
            let (service, timer) = (units().join(job.unit), units().join(timer_unit));
            std::fs::create_dir_all(units()).map_err(io)?;
            let exec =
                shlex::try_join(command.iter().copied()).map_err(|error| error.to_string())?;
            let text = format!(
                "[Unit]\nDescription={}\n\n[Service]\nType=oneshot\nExecStart={exec}\nWorkingDirectory={repo}\n\
                 Environment=\"PATH={PATH}\"\n",
                job.description
            );
            std::fs::write(&service, text).map_err(io)?;
            let text = format!(
                "[Unit]\nDescription=run {} on an interval\n\n[Timer]\nOnBootSec={minutes}min\n\
                 OnUnitActiveSec={minutes}min\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
                job.unit
            );
            std::fs::write(&timer, text).map_err(io)?;
            enable(timer_unit)?;
            done.push(format!(
                "installed and started {timer_unit} -> `kb {shown}` every {minutes}m",
            ));
            done.push(format!(
                "  repo:    {repo}\n  service: {}\n  timer:   {}",
                service.display(),
                timer.display()
            ));
            done.push(format!("  logs:    journalctl --user -u {} -f", job.unit));
            done.extend(linger_note());
        }
    }
    Ok(done.join("\n"))
}

/// Where `kb web <args>` can be reached.
fn url(args: &[&str]) -> String {
    let port = args.iter().skip_while(|arg| **arg != "--port").nth(1);
    format!("http://127.0.0.1:{}/", port.unwrap_or(&"4173"))
}

fn enable(unit: &str) -> Result<(), String> {
    call("systemctl", &["--user", "daemon-reload"]);
    let enabled = call("systemctl", &["--user", "enable", "--now", unit]);
    if enabled.as_ref().is_some_and(|o| o.status.success()) {
        return Ok(());
    }
    let why = enabled
        .as_ref()
        .map_or_else(|| "systemctl not found".into(), stderr);
    Err(format!("systemctl enable --now failed: {why}"))
}

/// The data repos the installed jobs work in.
pub fn repos(kind: Kind) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for job in [&WEB, &SYNC, &REMIND] {
        let dir = match kind {
            Kind::Launchd => plist::Value::from_file(agent(job)).ok().and_then(|plist| {
                let dir = plist.as_dictionary()?.get("WorkingDirectory")?;
                dir.as_string().map(String::from)
            }),
            Kind::Systemd => std::fs::read_to_string(units().join(job.unit))
                .ok()
                .and_then(|text| {
                    let dir = text
                        .lines()
                        .find_map(|l| l.strip_prefix("WorkingDirectory="));
                    dir.map(String::from)
                }),
        };
        found.extend(dir.map(PathBuf::from));
    }
    found
}

/// Point each installed job at this kb and restart it, keeping what it was told to do. Run after
/// an update, so that jobs written by another install work and `kb web` picks up the new code.
pub fn refresh(kind: Kind) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    let kb = this_kb()?;
    for job in [&WEB, &SYNC, &REMIND] {
        let pointed = |argv: &[String]| -> Vec<String> {
            std::iter::once(kb.clone())
                .chain(kb_args(argv).iter().cloned())
                .collect()
        };
        let (label, restarted) = match kind {
            Kind::Launchd => {
                let path = agent(job);
                if !path.exists() {
                    continue;
                }
                let mut plist =
                    plist::Value::from_file(&path).map_err(|error| error.to_string())?;
                let settings = plist.as_dictionary_mut().ok_or("not a launchd job")?;
                let argv: Vec<String> = settings
                    .get("ProgramArguments")
                    .and_then(plist::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|arg| arg.as_string().map(String::from))
                    .collect();
                let arguments = pointed(&argv).into_iter().map(plist::Value::from).collect();
                settings.insert("ProgramArguments".into(), plist::Value::Array(arguments));
                plist
                    .to_file_xml(&path)
                    .map_err(|error| error.to_string())?;
                (job.label, load(job, &path))
            }
            Kind::Systemd => {
                let path = units().join(job.unit);
                if !path.exists() {
                    continue;
                }
                let mut lines: Vec<String> = std::fs::read_to_string(&path)
                    .map_err(io)?
                    .split('\n')
                    .map(String::from)
                    .collect();
                if let Some(line) = lines.iter_mut().find(|line| line.starts_with("ExecStart=")) {
                    let argv = shlex::split(&line["ExecStart=".len()..]).unwrap_or_default();
                    let command = pointed(&argv);
                    let exec = shlex::try_join(command.iter().map(String::as_str))
                        .map_err(|error| error.to_string())?;
                    *line = format!("ExecStart={exec}");
                }
                std::fs::write(&path, lines.join("\n")).map_err(io)?;
                call("systemctl", &["--user", "daemon-reload"]);
                // timed jobs pick the new command up at their next run
                let restarted = match job.timer {
                    Some(_) => Ok(()),
                    None => match call("systemctl", &["--user", "restart", job.unit]) {
                        Some(output) if output.status.success() => Ok(()),
                        Some(output) => Err(stderr(&output)),
                        None => Err("systemctl not found".into()),
                    },
                };
                (job.unit, restarted)
            }
        };
        match restarted {
            Ok(()) => println!("refreshed {label}"),
            Err(why) => println!("error: couldn't restart {label}: {why}"),
        }
    }
    Ok(())
}

pub fn uninstall(kind: Kind, job: &Job) -> Result<(), String> {
    let (name, shown, removed) = match kind {
        Kind::Launchd => {
            bootout(job);
            let path = agent(job);
            (job.label, path.clone(), std::fs::remove_file(path).is_ok())
        }
        Kind::Systemd => {
            let name = job.timer.unwrap_or(job.unit);
            call("systemctl", &["--user", "disable", "--now", name]);
            let path = units().join(name);
            let mut removed = std::fs::remove_file(&path).is_ok();
            removed |= std::fs::remove_file(units().join(job.unit)).is_ok();
            if removed {
                call("systemctl", &["--user", "daemon-reload"]);
            }
            (name, path, removed)
        }
    };
    match removed {
        true => println!("stopped and removed {name} ({})", shown.display()),
        false => println!("{name} wasn't installed"),
    }
    Ok(())
}

pub struct State {
    pub installed: bool,
    pub running: bool,
    /// why it is not running: for launchd a sentence, for systemd the unit's state
    pub detail: Option<String>,
}

/// The file that says a job is installed.
fn unit_file(kind: Kind, job: &Job) -> PathBuf {
    match kind {
        Kind::Launchd => agent(job),
        Kind::Systemd => units().join(job.timer.unwrap_or(job.unit)),
    }
}

pub fn state(kind: Kind, job: &Job) -> State {
    let path = unit_file(kind, job);
    let found = |running, detail| State {
        installed: true,
        running,
        detail,
    };
    if !path.exists() {
        return State {
            installed: false,
            running: false,
            detail: Some("not installed".into()),
        };
    }
    match kind {
        Kind::Launchd => {
            let loaded = call(
                "launchctl",
                &["print", &format!("{}/{}", domain(), job.label)],
            );
            match loaded.filter(|o| o.status.success()) {
                Some(output) => found(
                    String::from_utf8_lossy(&output.stdout).contains("state = running"),
                    None,
                ),
                None => found(
                    false,
                    Some(format!(
                        "installed ({}) but not loaded -- run `install` again",
                        path.display()
                    )),
                ),
            }
        }
        Kind::Systemd => {
            let state = call(
                "systemctl",
                &["--user", "is-active", job.timer.unwrap_or(job.unit)],
            );
            let state = state
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            let active = state == "active";
            found(active, (!active).then_some(state))
        }
    }
}

/// Print how the job is. False if it is not installed or not running.
pub fn status(kind: Kind, job: &Job, install_command: &str) -> bool {
    let (state, path, timed) = (state(kind, job), unit_file(kind, job), job.timer.is_some());
    let detail = state.detail.clone().unwrap_or_default();
    if !state.installed {
        println!("{detail}");
        return false;
    }
    match kind {
        Kind::Launchd if !detail.is_empty() => {
            println!(
                "{}",
                detail.replace("`install`", &format!("`{install_command}`"))
            );
            false
        }
        // a timed job only runs while it is firing, so scheduled is healthy
        Kind::Launchd if timed => {
            println!("installed and scheduled ({})", path.display());
            true
        }
        Kind::Launchd => {
            let shown = if state.running {
                "running"
            } else {
                "loaded but not running"
            };
            println!("installed and {shown} ({})", path.display());
            state.running
        }
        Kind::Systemd => {
            let shown = if detail.is_empty() { "active" } else { &detail };
            let what = if timed { "timer " } else { "" };
            println!("installed ({}), {what}{shown}", path.display());
            state.running
        }
    }
}

/// The minutes in a systemd timer's `OnUnitActiveSec=`.
fn timer_minutes(unit: &str) -> Option<u64> {
    let value = unit
        .lines()
        .find_map(|line| line.strip_prefix("OnUnitActiveSec="))?;
    value.strip_suffix("min")?.parse().ok()
}

/// Minutes between runs of an installed timed job, if that can be read.
pub fn interval(kind: Kind, job: &Job) -> Option<u64> {
    match kind {
        Kind::Launchd => {
            let plist = plist::Value::from_file(agent(job)).ok()?;
            let seconds = plist
                .as_dictionary()?
                .get("StartInterval")?
                .as_unsigned_integer()?;
            Some(seconds / 60).filter(|minutes| *minutes > 0)
        }
        Kind::Systemd => timer_minutes(&std::fs::read_to_string(units().join(job.timer?)).ok()?),
    }
}

/// What an installed job asks kb to do, whichever kb wrote it.
fn kb_args(argv: &[String]) -> &[String] {
    let python = argv.first().is_some_and(|first| {
        let name = Path::new(first).file_name().unwrap_or_default();
        name.to_string_lossy().starts_with("python")
    });
    let launcher = match argv.get(1..3) {
        Some([flag, module]) if flag == "-m" && module == "pkb_cli" => 3,
        // a script run by Python, as before kb was a package
        _ if python => 2,
        _ => 1,
    };
    argv.get(launcher..).unwrap_or_default()
}

/// The path of this kb, for a job to run.
fn this_kb() -> Result<String, String> {
    let kb = crate::update::exe().map_err(|error| error.to_string())?;
    Ok(kb.to_string_lossy().into_owned())
}

/// One job's state as `--json` and the web app report it.
pub fn state_json(kind: Kind, job: &Job) -> Value {
    let state = state(kind, job);
    json!({"installed": state.installed, "running": state.running, "detail": state.detail})
}

/// Every job's state.
pub fn info() -> Value {
    let Some(kind) = kind() else {
        return json!({"supported": false, "kind": null});
    };
    let mut sync = state_json(kind, &SYNC);
    if sync["installed"] == true {
        sync["interval_minutes"] = interval(kind, &SYNC).into();
    }
    let (web, remind) = (state_json(kind, &WEB), state_json(kind, &REMIND));
    json!({"supported": true, "kind": kind.name(), "web": web, "sync": sync, "remind": remind})
}

/// The data repo a job should work on: `--repo`, else the one kb would use here.
pub fn repo(flag: Option<&str>) -> Result<PathBuf, String> {
    let Some(repo) = flag.filter(|repo| !repo.is_empty()) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_job_runs_however_it_was_written() {
        let args = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
            kb_args(&argv).join(" ")
        };
        assert_eq!(
            args(&["/usr/bin/python3", "-m", "pkb_cli", "web", "--no-open"]),
            "web --no-open"
        );
        assert_eq!(
            args(&["/v/bin/python3.12", "/checkout/scripts/kb", "sync"]),
            "sync"
        );
        assert_eq!(
            args(&["/home/a/.local/bin/kb", "remind", "check"]),
            "remind check"
        );
        assert_eq!(args(&["/home/python/kb", "sync"]), "sync");
        assert_eq!(args(&[]), "");
    }

    #[test]
    fn reads_a_timers_interval() {
        assert_eq!(
            timer_minutes("[Timer]\nOnBootSec=2min\nOnUnitActiveSec=30min\n"),
            Some(30)
        );
        assert_eq!(timer_minutes("[Timer]\n"), None);
    }
}
