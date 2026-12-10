//! Desktop notifications for `kb remind`.
//!
//! macOS shows a notification's icon and name from the app that posted it, so `kb remind
//! install` makes a copy of terminal-notifier.app with kb's own. Without it, and on Linux,
//! osascript and notify-send post them.
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::{config, editor};

const BUNDLE_ID: &str = "dev.pkb-cli.notifier";
const SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
const ICON: &[u8] = include_bytes!("../pkb_cli/templates/notifier/kb-reminder.png");
const MAC: bool = cfg!(target_os = "macos");

pub fn app_path() -> PathBuf {
    config::home().join("Applications/kb reminders.app")
}

/// The built "kb reminders" notifier, if there is one.
fn binary() -> Option<PathBuf> {
    let path = app_path().join("Contents/MacOS/terminal-notifier");
    (MAC && path.exists()).then_some(path)
}

/// The stock terminal-notifier.app to copy from.
fn source_app() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let found = std::env::split_paths(&paths)
        .map(|dir| dir.join("terminal-notifier"))
        .find(|p| p.is_file())?;
    [Some(found.clone()), found.canonicalize().ok()]
        .into_iter()
        .flatten()
        .find_map(|path| {
            let app = path.parent()?.parent()?.join("terminal-notifier.app");
            app.is_dir().then_some(app)
        })
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program} failed: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    let why = Some(said(&output.stderr))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| said(&output.stdout));
    Err(format!("{program} failed: {why}"))
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&source, &target)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&source)?, &target)?;
        } else {
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

fn info(path: &Path) -> Result<plist::Dictionary, String> {
    let value =
        plist::Value::from_file(path).map_err(|error| format!("{}: {error}", path.display()))?;
    value
        .into_dictionary()
        .ok_or_else(|| format!("{}: not a dictionary", path.display()))
}

/// Build ~/Applications/kb reminders.app. Left alone when it already matches, since signing it
/// again can make macOS forget the permission it was given.
fn build_app() -> Result<String, String> {
    let source = source_app()
        .ok_or("terminal-notifier isn't installed -- `brew install terminal-notifier`")?;
    let version = info(&source.join("Contents/Info.plist"))?;
    let version = version
        .get("CFBundleShortVersionString")
        .and_then(|v| v.as_string())
        .unwrap_or("?")
        .to_string();
    let hash: String = Sha256::digest(ICON)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let stamp = format!("{version}+{}", &hash[..12]);
    let app = app_path();
    let built = info(&app.join("Contents/Info.plist")).ok();
    let built = built
        .as_ref()
        .and_then(|i| i.get("KBBuiltFrom"))
        .and_then(|v| v.as_string());
    if built == Some(stamp.as_str()) && binary().is_some() {
        return Ok(format!(
            "kb reminders app is up to date ({})",
            app.display()
        ));
    }

    let temp = std::env::temp_dir().join(format!("kb-notifier-{}", std::process::id()));
    let result = assemble(&source, &temp, &stamp, &app);
    let _ = std::fs::remove_dir_all(&temp);
    result.map(|()| format!("built the kb reminders app ({})", app.display()))
}

fn assemble(source: &Path, temp: &Path, stamp: &str, app: &Path) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    let (iconset, png) = (temp.join("kb.iconset"), temp.join("kb-reminder.png"));
    std::fs::create_dir_all(&iconset).map_err(io)?;
    std::fs::write(&png, ICON).map_err(io)?;
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let retina = if scale == 2 { "@2x" } else { "" };
            let name = iconset.join(format!("icon_{size}x{size}{retina}.png"));
            let pixels = (size * scale).to_string();
            let args = [
                "-z".as_ref(),
                pixels.as_ref(),
                pixels.as_ref(),
                png.as_os_str(),
                "--out".as_ref(),
            ];
            run("sips", &[args.as_slice(), &[name.as_os_str()]].concat())?;
        }
    }
    let icns = temp.join("kb-reminder.icns");
    run(
        "iconutil",
        &[
            "-c".as_ref(),
            "icns".as_ref(),
            iconset.as_os_str(),
            "-o".as_ref(),
            icns.as_os_str(),
        ],
    )?;

    let staged = temp.join("kb reminders.app");
    copy_tree(source, &staged).map_err(io)?;
    let resources = staged.join("Contents/Resources");
    for entry in std::fs::read_dir(&resources).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|e| e == "icns") {
            std::fs::remove_file(path).map_err(io)?;
        }
    }
    std::fs::copy(&icns, resources.join("kb-reminder.icns")).map_err(io)?;
    let plist_path = staged.join("Contents/Info.plist");
    let mut details = info(&plist_path)?;
    for (key, value) in [
        ("CFBundleIdentifier", BUNDLE_ID),
        ("CFBundleName", "kb reminders"),
        ("CFBundleIconFile", "kb-reminder"),
        ("KBBuiltFrom", stamp),
    ] {
        details.insert(key.into(), value.into());
    }
    plist::Value::Dictionary(details)
        .to_file_xml(&plist_path)
        .map_err(|error| error.to_string())?;
    run(
        "codesign",
        &[
            "--force".as_ref(),
            "--deep".as_ref(),
            "-s".as_ref(),
            "-".as_ref(),
            staged.as_os_str(),
        ],
    )?;

    std::fs::create_dir_all(app.parent().unwrap_or(app)).map_err(io)?;
    if app.symlink_metadata().is_ok() {
        std::fs::remove_dir_all(app).map_err(io)?;
    }
    // the temporary folder may be on another disk
    std::fs::rename(&staged, app)
        .or_else(|_| copy_tree(&staged, app))
        .map_err(io)
}

#[derive(PartialEq)]
pub enum Status {
    Sent,
    /// macOS permission for the kb reminders app is off
    Denied,
    Failed,
    /// no notifier at all
    Unavailable,
}

/// Post a notification. The text is passed as arguments, never put into a script. Without
/// `fallback` the kb reminders app is the only thing tried, so a permission problem shows.
pub fn post(title: &str, message: &str, group: Option<&str>, fallback: bool) -> Status {
    let mut status = Status::Unavailable;
    if let Some(app) = binary() {
        let mut command = Command::new(app);
        command.args(["-title", title, "-message", message]);
        if let Some(group) = group {
            command.args(["-group", group]);
        }
        let code = command
            .output()
            .ok()
            .and_then(|output| output.status.code());
        if code == Some(0) {
            return Status::Sent;
        }
        status = if code == Some(3) {
            Status::Denied
        } else {
            Status::Failed
        };
        if !fallback {
            return status;
        }
    }
    let mut command = if MAC && editor::which("osascript") {
        let mut command = Command::new("osascript");
        command.args(["-e", "on run argv", "-e"]);
        command.arg("display notification (item 1 of argv) with title (item 2 of argv)");
        command.args(["-e", "end run", message, title]);
        command
    } else if editor::which("notify-send") {
        let mut command = Command::new("notify-send");
        command.args([title, message]);
        command
    } else {
        return status;
    };
    match command.output() {
        Ok(output) if output.status.success() => Status::Sent,
        _ => Status::Failed,
    }
}

fn permission_help() -> String {
    format!(
        "macOS isn't allowing notifications from \"kb reminders\" yet.\n  \
         System Settings -> Notifications -> kb reminders -> Allow Notifications\n  \
         (if you clicked Don't Allow earlier, this is the only place to undo it, or run:\n   \
         tccutil reset UserNotification {BUNDLE_ID})\n  then check with: kb remind test"
    )
}

/// Send a test notification the way reminders are sent, and say what to do if it failed.
pub fn test() -> Result<String, String> {
    let body = "You'll get a notification like this when a TODO comes due.";
    match post("kb reminders are on", body, Some("kb-remind-test"), false) {
        Status::Sent => Ok("sent a test notification -- if you don't see it, a Focus / Do Not Disturb \
                            mode may be holding it back"
            .into()),
        Status::Denied => {
            // only for a person at a terminal: a background job should not open windows
            if MAC && std::io::stdout().is_terminal() {
                let _ = Command::new("open").arg(SETTINGS_URL).output();
            }
            Err(permission_help())
        }
        Status::Failed => {
            Err("the notifier ran but failed -- run `kb remind test` again, or see `terminal-notifier -diagnose`".into())
        }
        Status::Unavailable if MAC => Err("no notifier available -- `brew install terminal-notifier`, then \
                                          `kb remind install` builds the kb reminders app"
            .into()),
        Status::Unavailable => Err("no notifier available -- install `notify-send` (libnotify)".into()),
    }
}

/// After the timer is installed, from the user's terminal: build the app and send a test, so a
/// missing permission shows up now. Returns whether it worked and what to tell the user.
pub fn finish_install() -> (bool, String) {
    let mut lines = Vec::new();
    if MAC {
        if source_app().is_some() {
            match build_app() {
                Ok(message) => lines.push(message),
                Err(message) => {
                    lines.push(message);
                    lines.push(
                        "falling back to osascript notifications (Script Editor's icon)".into(),
                    );
                }
            }
        } else {
            lines.push(
                "terminal-notifier isn't installed, so notifications will use osascript (Script Editor's icon) \
                 -- `brew install terminal-notifier` and re-run `kb remind install` for kb's own icon"
                    .into(),
            );
        }
    }
    let (ok, message) = match test() {
        Ok(message) => (true, message),
        Err(message) => (false, message),
    };
    lines.push(message);
    (ok, lines.join("\n"))
}

/// The notification permission in `terminal-notifier -diagnose`'s report.
fn permission(report: &str) -> Option<String> {
    report.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix("authorization")?;
        let value = rest.trim();
        (rest.starts_with(char::is_whitespace) && !value.is_empty()).then(|| value.to_lowercase())
    })
}

/// What macOS says about the kb reminders app. Asking does not prompt anyone.
pub fn authorization() -> Option<String> {
    let mut child = Command::new(binary()?)
        .arg("-diagnose")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().ok()?;
    permission(&String::from_utf8_lossy(&output.stdout))
}

/// Whether what macOS says about the app lets it show notifications.
pub fn allowed(authorization: Option<&str>) -> bool {
    authorization.is_some_and(|a| a.starts_with("authorized") || a == "provisional")
}

/// Open System Settings at the Notifications pane.
pub fn open_settings() -> bool {
    MAC && Command::new("open")
        .arg(SETTINGS_URL)
        .output()
        .is_ok_and(|out| out.status.success())
}

pub fn built() -> bool {
    binary().is_some()
}

/// Whether the stock terminal-notifier.app is there to copy.
pub fn installable() -> bool {
    source_app().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_permission() {
        let report = "x\n  authorization   Not Requested Yet  \n";
        assert_eq!(permission(report).as_deref(), Some("not requested yet"));
        assert_eq!(permission("nothing"), None);
    }
}
