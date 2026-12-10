//! kb's per-user background jobs: launchd on macOS, systemd --user on Linux.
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

/// Installing and refreshing it wait for the web server to be ported.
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

/// Run `kb <args>` every `minutes`, from the data repo at `root`.
pub fn install(
    kind: Kind,
    job: &Job,
    root: &Path,
    args: &[&str],
    minutes: u32,
) -> Result<String, String> {
    let io = |error: std::io::Error| error.to_string();
    let kb = std::env::current_exe()
        .map_err(io)?
        .to_string_lossy()
        .into_owned();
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
            plist.insert("StartInterval".into(), (u64::from(minutes) * 60).into());
            plist.insert("StandardOutPath".into(), log(".log").into());
            plist.insert("StandardErrorPath".into(), log(".err.log").into());
            let environment = plist::Dictionary::from_iter([("PATH", PATH)]);
            plist.insert("EnvironmentVariables".into(), environment.into());
            plist.sort_keys();
            plist::Value::Dictionary(plist)
                .to_file_xml(&path)
                .map_err(|error| error.to_string())?;
            load(job, &path)?;
            done.push(format!(
                "installed and started {} -> `kb {shown}` every {minutes}m",
                job.label
            ));
            done.push(format!(
                "  repo:  {repo}\n  plist: {}\n  logs:  {}",
                path.display(),
                log(".log")
            ));
        }
        Kind::Systemd => {
            let timer_unit = job.timer.ok_or("not a timed job")?;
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
            call("systemctl", &["--user", "daemon-reload"]);
            let enabled = call("systemctl", &["--user", "enable", "--now", timer_unit]);
            if !enabled.as_ref().is_some_and(|o| o.status.success()) {
                let why = enabled
                    .as_ref()
                    .map_or_else(|| "systemctl not found".into(), stderr);
                return Err(format!("systemctl enable --now failed: {why}"));
            }
            done.push(format!(
                "installed and started {timer_unit} -> `kb {shown}` every {minutes}m",
            ));
            done.push(format!(
                "  repo:    {repo}\n  service: {}\n  timer:   {}",
                service.display(),
                timer.display()
            ));
            done.push(format!("  logs:    journalctl --user -u {} -f", job.unit));
            if let Some(note) = linger_note() {
                done.push(note);
            }
        }
    }
    Ok(done.join("\n"))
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
    fn reads_a_timers_interval() {
        assert_eq!(
            timer_minutes("[Timer]\nOnBootSec=2min\nOnUnitActiveSec=30min\n"),
            Some(30)
        );
        assert_eq!(timer_minutes("[Timer]\n"), None);
    }
}
