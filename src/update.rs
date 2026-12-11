//! `kb update`: replace this program with the latest release's. Nothing is touched until the
//! download matches its checksum and says it is that release.
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{remind_push, service, setup};

const CURRENT: &str = env!("KB_VERSION");
const RELEASE_ASSET: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("kb-aarch64-apple-darwin")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("kb-x86_64-unknown-linux-musl")
} else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Some("kb-x86_64-pc-windows-msvc.exe")
} else {
    None
};

/// This program's file. Asked first at startup: once an update has replaced it, Linux no longer
/// gives its name.
pub fn exe() -> std::io::Result<PathBuf> {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    if let Some(path) = EXE.get() {
        return Ok(path.clone());
    }
    let path = std::env::current_exe()?;
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    // canonicalize gives Windows paths a prefix that other programs choke on
    let text = path.to_string_lossy();
    let path = match text.strip_prefix(r"\\?\") {
        Some(plain) => PathBuf::from(plain),
        None => path,
    };
    Ok(EXE.get_or_init(|| path).clone())
}

/// The checkout this program was built in, if it was.
fn checkout(exe: &Path) -> Option<&Path> {
    exe.ancestors()
        .filter(|dir| dir.file_name().is_some_and(|name| name == "target"))
        .filter_map(Path::parent)
        .find(|root| root.join("Cargo.toml").is_file() && root.join(".git").exists())
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split('+')
        .next()
        .unwrap_or_default()
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    // the operating system verifies certificates, as behind a TLS-inspecting proxy it must
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(600)))
        .user_agent("pkb-cli")
        .build()
        .into();
    agent.get(url).call()
}

struct Release {
    version: String,
    assets: Vec<(String, String)>,
}

/// What `kb update` would do, without doing it.
struct Plan {
    latest: Option<Release>,
    available: bool,
    detail: Option<String>,
    error: Option<String>,
}

fn setting(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.into())
}

/// None if there has been no release.
fn latest(repo: &str) -> Result<Option<Release>, String> {
    let api = setting("PKB_CLI_API", "https://api.github.com");
    let url = format!("{}/repos/{repo}/releases/latest", api.trim_end_matches('/'));
    let mut response = match get(&url) {
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        other => other.map_err(|error| error.to_string())?,
    };
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    let data: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let tag = data["tag_name"].as_str().ok_or("the release has no tag")?;
    let tag = tag.strip_prefix("pkb-cli-").unwrap_or(tag);
    let assets = data["assets"].as_array().into_iter().flatten();
    Ok(Some(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_string(),
        assets: assets
            .filter_map(|asset| {
                Some((
                    asset["name"].as_str()?.to_string(),
                    asset["browser_download_url"].as_str()?.to_string(),
                ))
            })
            .collect(),
    }))
}

fn plan() -> Plan {
    let mut plan = Plan {
        latest: None,
        available: false,
        detail: None,
        error: None,
    };
    if let Ok(exe) = exe() {
        if let Some(root) = checkout(&exe) {
            plan.error = Some(format!(
                "this kb was built in {} -- update it there: git pull && cargo build --release",
                root.display()
            ));
            return plan;
        }
    }
    let repo = setting("PKB_CLI_REPO", "dantuck/pkb-cli");
    match latest(&repo) {
        Err(why) => plan.error = Some(format!("couldn't check for updates: {why}")),
        Ok(None) => {
            plan.detail = Some(format!(
                "kb {CURRENT}: no releases published for {repo} yet"
            ));
        }
        Ok(Some(release)) => {
            plan.available = numbers(&release.version) > numbers(CURRENT);
            plan.detail = Some(match plan.available {
                true => format!("kb {} is available (you have {CURRENT})", release.version),
                false => format!("kb is up to date ({CURRENT})"),
            });
            plan.latest = Some(release);
        }
    }
    plan
}

/// The plan as the web app's Manage panel reads it.
pub fn info() -> Value {
    let plan = plan();
    json!({
        "mode": "release",
        "current": CURRENT,
        "latest": plan.latest.map(|release| release.version),
        "update_available": plan.available,
        "can_update": plan.available,
        "command": plan.available.then_some("kb update"),
        "installer": Value::Null,
        "detail": plan.detail,
        "error": plan.error,
    })
}

/// Put `release` where `exe` is.
fn replace(exe: &Path, release: &Release) -> Result<(), String> {
    let name = RELEASE_ASSET.ok_or("there are no release binaries for this platform")?;
    let url = |name: &str| {
        let found = release.assets.iter().find(|(asset, _)| asset == name);
        found.map(|(_, url)| url.as_str()).ok_or_else(|| {
            format!(
                "kb {} is out, but its binary for this platform isn't attached yet -- try again in a few minutes",
                release.version
            )
        })
    };
    let (program, checksum) = (url(name)?, url(&format!("{name}.sha256"))?);
    let folder = exe.parent().ok_or("this program has no folder")?;
    let cant_write =
        |why: std::io::Error| format!("can't write to {}: {why}", folder.to_string_lossy());
    // beside the old one, so that the swap is one rename
    let new = folder.join(format!(
        ".kb-update-{}{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));
    let out = std::fs::File::create(&new).map_err(cant_write)?;
    let done = fetch(program, checksum, out, &new, &release.version)
        .and_then(|()| swap(&new, exe).map_err(cant_write));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

fn fetch(
    program: &str,
    checksum: &str,
    mut out: std::fs::File,
    new: &Path,
    version: &str,
) -> Result<(), String> {
    let failed = |why: String| format!("couldn't download kb {version}: {why}");
    let expected = get(checksum)
        .map_err(|why| failed(why.to_string()))?
        .body_mut()
        .read_to_string()
        .map_err(|why| failed(why.to_string()))?;
    let mut response = get(program).map_err(|why| failed(why.to_string()))?;
    std::io::copy(&mut response.body_mut().as_reader(), &mut out)
        .map_err(|why| failed(why.to_string()))?;
    drop(out);
    let bytes = std::fs::read(new).map_err(|why| failed(why.to_string()))?;
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if expected.split_whitespace().next() != Some(digest.as_str()) {
        return Err(failed("its checksum doesn't match".into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))
            .map_err(|why| failed(why.to_string()))?;
    }
    let says = Command::new(new)
        .arg("--version")
        .stdin(Stdio::null())
        .output();
    let starts = says.is_ok_and(|out| {
        out.status.success()
            && String::from_utf8_lossy(&out.stdout).trim() == format!("kb {version}")
    });
    match starts {
        true => Ok(()),
        false => Err(format!(
            "the downloaded kb {version} wouldn't start here, so this one stays"
        )),
    }
}

#[cfg(not(windows))]
fn swap(new: &Path, exe: &Path) -> std::io::Result<()> {
    std::fs::rename(new, exe)
}

/// Windows won't overwrite a running program, but lets it be renamed.
#[cfg(windows)]
fn swap(new: &Path, exe: &Path) -> std::io::Result<()> {
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

/// Have the new program finish: it knows what this release changed. `unattended` is for `kb web`,
/// which restarts its own service once it has answered.
fn follow_up(exe: &Path, unattended: bool) {
    let run = |args: &[&str]| {
        if let Err(why) = Command::new(exe).args(args).status() {
            eprintln!("warning: couldn't run kb {}: {why}", args.join(" "));
        }
    };
    run(&["__after-update"]);
    if !unattended && service::kind().is_some() {
        run(&["service", "refresh"]);
    }
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if !unattended && terminal {
        run(&["remind", "push", "deploy", "--ask"]);
    } else if remind_push::settings().is_some() {
        println!(
            "the phone-reminder Worker wasn't updated here -- run `kb remind push deploy` \
             in a terminal to update it"
        );
    }
}

/// Run by the new program straight after it has replaced the old one.
pub fn after() -> Result<(), String> {
    setup::refresh_skill().map(|_| ())
}

/// The exit code of `kb update`.
pub fn run(check: bool, unattended: bool) -> u8 {
    let plan = plan();
    if let Some(detail) = &plan.detail {
        println!("{detail}");
    }
    if plan.available && check {
        println!("run `kb update` to upgrade");
        return 1;
    }
    if let Some(error) = &plan.error {
        eprintln!("error: {error}");
        return 1;
    }
    let Some(release) = plan.latest.filter(|_| plan.available) else {
        return 0;
    };
    let done = exe()
        .map_err(|why| why.to_string())
        .and_then(|exe| replace(&exe, &release).map(|()| exe));
    match done {
        Ok(exe) => {
            follow_up(&exe, unattended);
            println!("updated -- run `kb setup` again if this changed onboarding behavior (e.g. hook logic).");
            0
        }
        Err(why) => {
            eprintln!("error: {why}");
            1
        }
    }
}
