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

use crate::{config, remind_push, service, setup};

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

/// One dot-separated part of a pre-release, such as the `beta` and `2` of `-beta.2`.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// Compared as a number, and before any text.
    Number(u64),
    Text(String),
}

/// A version in the order releases come out: the numbers first; then a version with a
/// pre-release part (`-beta.2`) comes before the same version without one, and pre-releases
/// compare part by part. Anything after a `+` is build information and does not count.
#[derive(Debug, PartialEq, Eq)]
struct Version {
    numbers: Vec<u64>,
    pre: Option<Vec<Part>>,
}

impl Version {
    fn parse(version: &str) -> Version {
        let version = version.trim().trim_start_matches('v');
        let version = version.split('+').next().unwrap_or_default();
        let (main, pre) = match version.split_once('-') {
            Some((main, pre)) => (main, Some(pre)),
            None => (version, None),
        };
        let mut numbers: Vec<u64> = main
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect();
        // 0.31 and 0.31.0 are the same release
        while numbers.last() == Some(&0) {
            numbers.pop();
        }
        let pre = pre.map(|pre| {
            pre.split('.')
                .map(|part| match part.parse() {
                    Ok(number) => Part::Number(number),
                    Err(_) => Part::Text(part.to_string()),
                })
                .collect()
        });
        Version { numbers, pre }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::{Equal, Greater, Less};
        match self.numbers.cmp(&other.numbers) {
            Equal => match (&self.pre, &other.pre) {
                (None, None) => Equal,
                (Some(_), None) => Less,
                (None, Some(_)) => Greater,
                (Some(a), Some(b)) => a.cmp(b),
            },
            order => order,
        }
    }
}

/// Whether `version` is a later release than `than`.
fn newer(version: &str, than: &str) -> bool {
    Version::parse(version) > Version::parse(than)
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
    /// A second line, for what the channel means here.
    note: Option<String>,
    channel: &'static str,
    error: Option<String>,
}

fn setting(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.into())
}

/// One release, as GitHub describes it.
fn release_from(data: &Value) -> Result<Release, String> {
    let tag = data["tag_name"].as_str().ok_or("the release has no tag")?;
    let tag = tag.strip_prefix("pkb-cli-").unwrap_or(tag);
    let assets = data["assets"].as_array().into_iter().flatten();
    Ok(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_string(),
        assets: assets
            .filter_map(|asset| {
                Some((
                    asset["name"].as_str()?.to_string(),
                    asset["browser_download_url"].as_str()?.to_string(),
                ))
            })
            .collect(),
    })
}

/// The newest of `releases` by version, not by the order they were made in: a stable release can
/// come out after a beta of a later version, and a beta of the next one after that. Drafts are not
/// published, so they are not offered.
fn newest(releases: &[Value]) -> Result<Option<Release>, String> {
    let mut found: Option<Release> = None;
    for data in releases.iter().filter(|data| data["draft"] != true) {
        let release = release_from(data)?;
        let later = found
            .as_ref()
            .is_none_or(|best| newer(&release.version, &best.version));
        if later {
            found = Some(release);
        }
    }
    Ok(found)
}

/// Whether `version` is a beta, or another pre-release.
fn is_beta(version: &str) -> bool {
    Version::parse(version).pre.is_some()
}

/// What to tell someone running `current` about `latest`, the release their channel offers: the
/// line about it, and a note on the channel if it has something to say.
fn describe(current: &str, channel: &str, latest: &str) -> (String, Option<String>) {
    let detail = if newer(latest, current) {
        format!("kb {latest} is available (you have {current})")
    } else if is_beta(current) && channel == "stable" {
        format!(
            "kb {current} is a beta build, ahead of the stable {latest}; \
             it stays on this one until a stable release is newer"
        )
    } else {
        format!("kb is up to date ({current})")
    };
    let note = (channel == "beta" && !is_beta(latest))
        .then(|| "channel: beta -- no beta is newer than this stable release yet".to_string());
    (detail, note)
}

fn read_json(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<Option<Value>, String> {
    let mut response = match response {
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        other => other.map_err(|error| error.to_string())?,
    };
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// The release to update to: on stable, GitHub's latest, which is never a pre-release; on beta, the
/// newest of the recent releases, pre-releases included. None if there has been no release.
fn latest(repo: &str, channel: &str) -> Result<Option<Release>, String> {
    let api = setting("PKB_CLI_API", "https://api.github.com");
    let base = format!("{}/repos/{repo}/releases", api.trim_end_matches('/'));
    if channel == "beta" {
        let Some(data) = read_json(get(&format!("{base}?per_page=30")))? else {
            return Ok(None);
        };
        let list = data
            .as_array()
            .ok_or("GitHub's list of releases isn't a list")?;
        return newest(list);
    }
    match read_json(get(&format!("{base}/latest")))? {
        Some(data) => release_from(&data).map(Some),
        None => Ok(None),
    }
}

fn plan() -> Plan {
    let mut plan = Plan {
        latest: None,
        available: false,
        detail: None,
        note: None,
        channel: config::channel().0,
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
    match latest(&repo, plan.channel) {
        Err(why) => plan.error = Some(format!("couldn't check for updates: {why}")),
        Ok(None) => {
            plan.detail = Some(format!(
                "kb {CURRENT}: no releases published for {repo} yet"
            ));
        }
        Ok(Some(release)) => {
            plan.available = newer(&release.version, CURRENT);
            let (detail, note) = describe(CURRENT, plan.channel, &release.version);
            plan.detail = Some(detail);
            plan.note = note;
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
        "channel": plan.channel,
        "detail": plan.detail.map(|detail| match plan.note {
            Some(note) => format!("{detail}\n{note}"),
            None => detail,
        }),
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
    if let Some(note) = &plan.note {
        println!("{note}");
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Each version is older than the one after it.
    const IN_ORDER: &[&str] = &[
        "0.30.0",
        "0.31.0-beta.1",
        "0.31.0-beta.2",
        "0.31.0-beta.10",
        "0.31.0-rc.1",
        "0.31.0",
        "0.31.1-beta.1",
        "0.31.1",
        "0.40.0",
        "1.0.0-beta.1",
        "1.0.0",
    ];

    #[test]
    fn every_version_is_older_than_the_ones_after_it() {
        for (at, older) in IN_ORDER.iter().enumerate() {
            for newer_one in &IN_ORDER[at + 1..] {
                assert!(
                    newer(newer_one, older),
                    "{newer_one} should be newer than {older}"
                );
                assert!(
                    !newer(older, newer_one),
                    "{older} should not be newer than {newer_one}"
                );
            }
        }
    }

    fn releases(tags: &[(&str, bool)]) -> Vec<Value> {
        tags.iter()
            .map(|(tag, draft)| json!({"tag_name": tag, "draft": draft, "assets": []}))
            .collect()
    }

    #[test]
    fn the_newest_release_is_by_version_and_not_by_when_it_was_made() {
        let list = releases(&[
            ("v0.31.0-beta.9", false),
            ("v0.31.0-beta.10", false),
            ("v0.30.5", false),
        ]);
        assert_eq!(newest(&list).unwrap().unwrap().version, "0.31.0-beta.10");
        let list = releases(&[("v0.31.0-beta.2", false), ("v0.31.0", false)]);
        assert_eq!(newest(&list).unwrap().unwrap().version, "0.31.0");
        assert!(newest(&[]).unwrap().is_none());
    }

    #[test]
    fn a_draft_is_never_offered() {
        let list = releases(&[("v0.32.0-beta.1", true), ("v0.31.0", false)]);
        assert_eq!(newest(&list).unwrap().unwrap().version, "0.31.0");
        assert!(newest(&releases(&[("v0.32.0", true)])).unwrap().is_none());
    }

    #[test]
    fn what_each_channel_tells_the_person_running_a_version() {
        let said = |current, channel, latest| describe(current, channel, latest);
        assert_eq!(
            said("0.30.0", "stable", "0.31.0").0,
            "kb 0.31.0 is available (you have 0.30.0)"
        );
        assert_eq!(
            said("0.31.0", "stable", "0.31.0"),
            ("kb is up to date (0.31.0)".into(), None)
        );
        // on a beta build, with stable behind: stay, and say why
        let (detail, note) = said("0.31.0-beta.2", "stable", "0.30.0");
        assert!(
            detail.starts_with("kb 0.31.0-beta.2 is a beta build, ahead of the stable 0.30.0"),
            "{detail}"
        );
        assert!(detail.contains("stays on this one until a stable release is newer"));
        assert_eq!(note, None);
        // stable caught up: move to it
        assert_eq!(
            said("0.31.0-beta.2", "stable", "0.31.0").0,
            "kb 0.31.0 is available (you have 0.31.0-beta.2)"
        );
        // on the beta channel, a beta is on offer: no note; none newer than stable: a note
        assert_eq!(said("0.30.0", "beta", "0.31.0-beta.1").1, None);
        assert!(said("0.30.0", "beta", "0.30.0")
            .1
            .unwrap()
            .contains("no beta is newer"));
        assert_eq!(
            said("0.31.0-beta.1", "beta", "0.31.0-beta.1").0,
            "kb is up to date (0.31.0-beta.1)"
        );
    }

    #[test]
    fn a_version_is_not_newer_than_itself() {
        for version in IN_ORDER {
            assert!(!newer(version, version), "{version}");
        }
    }

    #[test]
    fn build_metadata_does_not_count() {
        assert!(!newer("0.31.0+abc", "0.31.0"));
        assert!(!newer("0.31.0", "0.31.0+abc"));
        assert!(!newer("0.0.0+unknown", "0.0.0"));
        assert!(newer("0.31.0-beta.2+abc", "0.31.0-beta.1"));
    }

    #[test]
    fn a_leading_v_and_a_missing_part_do_not_matter() {
        assert!(newer("v0.31.0", "0.30.9"));
        assert!(!newer("0.31", "0.31.0"));
        assert!(!newer("0.31.0", "0.31"));
    }

    #[test]
    fn numbers_in_a_pre_release_compare_as_numbers() {
        assert!(newer("0.31.0-beta.10", "0.31.0-beta.9"));
        assert!(newer("0.31.0-beta.2", "0.31.0-alpha.9"));
        assert!(newer("0.31.0-beta.1.1", "0.31.0-beta.1"));
    }
}
