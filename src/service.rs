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
    timer: &'static str,
    log: &'static str,
    description: &'static str,
}

pub const REMIND: Job = Job {
    label: "dev.pkb-cli.remind",
    unit: "kb-remind.service",
    timer: "kb-remind.timer",
    log: "kb-remind",
    description: "kb remind -- notify about due TODOs",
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
) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    let kb = std::env::current_exe()
        .map_err(io)?
        .to_string_lossy()
        .into_owned();
    let command: Vec<&str> = std::iter::once(kb.as_str())
        .chain(args.iter().copied())
        .collect();
    let (shown, repo) = (args.join(" "), root.display());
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
            println!(
                "installed and started {} -> `kb {shown}` every {minutes}m",
                job.label
            );
            println!(
                "  repo:  {repo}\n  plist: {}\n  logs:  {}",
                path.display(),
                log(".log")
            );
        }
        Kind::Systemd => {
            let (service, timer) = (units().join(job.unit), units().join(job.timer));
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
            let enabled = call("systemctl", &["--user", "enable", "--now", job.timer]);
            if !enabled.as_ref().is_some_and(|o| o.status.success()) {
                let why = enabled
                    .as_ref()
                    .map_or_else(|| "systemctl not found".into(), stderr);
                return Err(format!("systemctl enable --now failed: {why}"));
            }
            println!(
                "installed and started {} -> `kb {shown}` every {minutes}m",
                job.timer
            );
            println!(
                "  repo:    {repo}\n  service: {}\n  timer:   {}",
                service.display(),
                timer.display()
            );
            println!("  logs:    journalctl --user -u {} -f", job.unit);
            if let Some(note) = linger_note() {
                println!("{note}");
            }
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
            call("systemctl", &["--user", "disable", "--now", job.timer]);
            let timer = units().join(job.timer);
            let mut removed = std::fs::remove_file(&timer).is_ok();
            removed |= std::fs::remove_file(units().join(job.unit)).is_ok();
            if removed {
                call("systemctl", &["--user", "daemon-reload"]);
            }
            (job.timer, timer, removed)
        }
    };
    match removed {
        true => println!("stopped and removed {name} ({})", shown.display()),
        false => println!("{name} wasn't installed"),
    }
    Ok(())
}

/// Print how the job is. False if it is not scheduled.
pub fn status(kind: Kind, job: &Job, install_command: &str) -> bool {
    match kind {
        Kind::Launchd => {
            let path = agent(job);
            if !path.exists() {
                println!("not installed");
                return false;
            }
            let loaded = call(
                "launchctl",
                &["print", &format!("{}/{}", domain(), job.label)],
            );
            if !loaded.is_some_and(|o| o.status.success()) {
                println!(
                    "installed ({}) but not loaded -- run `{install_command}` again",
                    path.display()
                );
                return false;
            }
            // a timed job only runs while it is firing, so scheduled is healthy
            println!("installed and scheduled ({})", path.display());
            true
        }
        Kind::Systemd => {
            let path = units().join(job.timer);
            if !path.exists() {
                println!("not installed");
                return false;
            }
            let state = call("systemctl", &["--user", "is-active", job.timer]);
            let state = state
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            let shown = if state.is_empty() { "active" } else { &state };
            println!("installed ({}), timer {shown}", path.display());
            state == "active"
        }
    }
}
