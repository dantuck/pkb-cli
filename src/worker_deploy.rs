//! `kb remind push deploy`: put the phone-reminder Worker live, or update it, through wrangler.
use std::io::{IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

use regex::Regex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::{config, editor, remind_push};

include!(concat!(env!("OUT_DIR"), "/worker.rs"));

const DB_NAME: &str = "kb-reminders";
// the one line of wrangler.jsonc the database id is added after
const DB_NAME_LINE: &str = r#""database_name": "kb-reminders","#;
const MANIFEST: &str = ".kb-manifest"; // the files the last copy put there
const DEPLOYED: &str = ".kb-deployed"; // fingerprint of the source last deployed

/// The first JSON value in what wrangler printed, which may start with a banner.
fn json_from(text: &str) -> Option<Value> {
    text.match_indices(['[', '{']).find_map(|(at, _)| {
        serde_json::Deserializer::from_str(&text[at..])
            .into_iter::<Value>()
            .next()?
            .ok()
    })
}

/// The deployed address in `wrangler deploy`'s output.
fn found_url(output: &str) -> Option<String> {
    let pattern = Regex::new(r"https://[A-Za-z0-9.-]+\.workers\.dev").ok()?;
    pattern.find(output).map(|found| found.as_str().to_string())
}

/// Where `kb remind push init` puts the Worker, kept across upgrades.
pub fn worker_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    base.unwrap_or_else(|| config::home().join(".local/share"))
        .join("pkb-cli/worker")
}

fn database_id(config: &Path) -> Option<String> {
    let text = std::fs::read_to_string(config).ok()?;
    let pattern = Regex::new(r#""database_id"\s*:\s*"([0-9A-Fa-f-]{36})""#).ok()?;
    Some(pattern.captures(&text)?[1].to_string())
}

/// False if wrangler.jsonc no longer has the line the id is added after.
fn set_database_id(config: &Path, id: &str) -> Result<bool, String> {
    if database_id(config).is_some() {
        return Ok(true);
    }
    let text = std::fs::read_to_string(config).map_err(|error| error.to_string())?;
    if !text.contains(DB_NAME_LINE) {
        return Ok(false);
    }
    let added = format!("{DB_NAME_LINE} \"database_id\": \"{id}\",");
    std::fs::write(config, text.replacen(DB_NAME_LINE, &added, 1))
        .map_err(|error| error.to_string())?;
    Ok(true)
}

/// A fingerprint of the Worker source, the same as Python kb's, so that switching between them
/// does not redeploy. Dotfiles are not deployed and not counted.
fn source_hash() -> String {
    let mut digest = Sha256::new();
    for (name, bytes) in WORKER {
        if !name.split('/').any(|part| part.starts_with('.')) {
            digest.update(name.as_bytes());
            digest.update(bytes);
        }
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Delete files a previous copy shipped that this one does not, and folders that empties.
fn prune(dest: &Path, stale: impl Iterator<Item = String>) {
    for name in stale {
        let relative = Path::new(&name);
        // a tampered list must not delete anything elsewhere
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            continue;
        }
        let path = dest.join(relative);
        if std::fs::remove_file(&path).is_err() {
            continue;
        }
        let mut parent = path.parent();
        while let Some(folder) = parent.filter(|folder| *folder != dest) {
            // fails, and stops, at the first folder that still holds something
            if std::fs::remove_dir(folder).is_err() {
                break;
            }
            parent = folder.parent();
        }
    }
}

/// Copy the Worker source into `dest`, or refresh the copy there, keeping what is the user's:
/// node_modules, the database id and any file of their own.
pub fn init(dest: Option<&str>) -> Result<PathBuf, String> {
    let fail = |error: std::io::Error| error.to_string();
    let dest = match dest {
        Some(text) => match text.strip_prefix("~/") {
            Some(rest) => config::home().join(rest),
            None => PathBuf::from(text),
        },
        None => worker_dir(),
    };
    let dest = std::path::absolute(dest).map_err(fail)?;
    let wrangler = dest.join("wrangler.jsonc");
    let database = database_id(&wrangler);
    let manifest = dest.join(MANIFEST);
    let before = std::fs::read_to_string(&manifest).ok();
    let mut shipped: Vec<String> = before
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // shipped by releases from before the list was kept
    shipped.push("public/icon.png".into());

    for (name, bytes) in WORKER {
        let path = dest.join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(&dest)).map_err(fail)?;
        std::fs::write(&path, bytes).map_err(fail)?;
    }
    let current: Vec<&str> = WORKER.iter().map(|(name, _)| *name).collect();
    prune(
        &dest,
        shipped
            .into_iter()
            .filter(|name| !current.contains(&name.as_str())),
    );
    std::fs::write(&manifest, serde_json::json!(current).to_string()).map_err(fail)?;
    if let Some(id) = database {
        set_database_id(&wrangler, &id)?;
    }
    Ok(dest)
}

fn command(dest: &Path, argv: &[&str]) -> Command {
    let mut command = Command::new(argv[0]);
    command.args(&argv[1..]).current_dir(dest);
    command
}

/// Run with the terminal attached.
fn stream(dest: &Path, argv: &[&str], what: &str) -> Result<(), String> {
    let status = command(dest, argv)
        .status()
        .map_err(|error| format!("{what} failed: {error}"))?;
    must(status, what)
}

fn must(status: ExitStatus, what: &str) -> Result<(), String> {
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(format!("{what} failed (exit {code})")),
        None => Err(format!("{what} failed ({status})")),
    }
}

/// Run quietly: whether it succeeded, and what it printed.
fn capture(dest: &Path, argv: &[&str]) -> (bool, String) {
    match command(dest, argv).output() {
        Ok(output) => (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        ),
        Err(_) => (false, String::new()),
    }
}

/// Copy everything `from` gives to stdout, and keep it.
fn copy_out(mut from: impl Read) -> Vec<u8> {
    let (mut kept, mut chunk) = (Vec::new(), [0; 4096]);
    // Linux reports the end of a terminal as an error
    while let Ok(read @ 1..) = from.read(&mut chunk) {
        kept.extend_from_slice(&chunk[..read]);
        let mut out = std::io::stdout();
        let _ = out.write_all(&chunk[..read]).and_then(|()| out.flush());
    }
    kept
}

/// Run with output on a pseudo-terminal, so wrangler asks its questions as it would in a
/// terminal, while a copy is kept. Answers are typed straight to it.
#[cfg(unix)]
fn tee(mut command: Command) -> std::io::Result<(ExitStatus, Vec<u8>)> {
    use std::os::fd::FromRawFd;

    let (mut master, mut slave) = (0, 0);
    use std::ptr::null_mut;
    // SAFETY: openpty fills the two descriptors; the other arguments are optional
    if unsafe { libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: both were just opened, and nothing else owns them
    let (master, slave) = unsafe {
        (
            std::fs::File::from_raw_fd(master),
            std::fs::File::from_raw_fd(slave),
        )
    };
    // the child must not hold the master, or reading never ends
    // SAFETY: setting a flag on a descriptor we own
    unsafe {
        libc::fcntl(
            std::os::fd::AsRawFd::as_raw_fd(&master),
            libc::F_SETFD,
            libc::FD_CLOEXEC,
        )
    };
    command.stdout(slave.try_clone()?).stderr(slave);
    let mut child = command.spawn()?;
    // closes this process's copies of the other end
    drop(command);
    let kept = copy_out(master);
    Ok((child.wait()?, kept))
}

#[cfg(not(unix))]
fn tee(mut command: Command) -> std::io::Result<(ExitStatus, Vec<u8>)> {
    let mut child = command.stdout(std::process::Stdio::piped()).spawn()?;
    let kept = child.stdout.take().map(copy_out).unwrap_or_default();
    Ok((child.wait()?, kept))
}

/// The package manager's install command and how it runs wrangler.
fn tools() -> Result<(&'static [&'static str], &'static [&'static str]), String> {
    if !editor::which("node") {
        return Err(
            "Node.js is needed to deploy the Worker -- install it (https://nodejs.org), then run \
                    `kb remind push deploy` again"
                .into(),
        );
    }
    if editor::which("pnpm") {
        Ok((&["pnpm", "install"], &["pnpm", "exec", "wrangler"]))
    } else if editor::which("npm") {
        Ok((&["npm", "install"], &["npx", "wrangler"]))
    } else {
        Err("pnpm or npm is needed to deploy the Worker -- install one, then run `kb remind push deploy` again".into())
    }
}

struct Wrangler<'a> {
    dest: &'a Path,
    prefix: &'static [&'static str],
}

impl Wrangler<'_> {
    fn argv<'b>(&self, args: &[&'b str]) -> Vec<&'b str> {
        self.prefix
            .iter()
            .copied()
            .chain(args.iter().copied())
            .collect()
    }

    fn capture(&self, args: &[&str]) -> (bool, String) {
        capture(self.dest, &self.argv(args))
    }

    fn stream(&self, args: &[&str], what: &str) -> Result<(), String> {
        stream(self.dest, &self.argv(args), what)
    }

    fn log_in(&self) -> Result<(), String> {
        let logged_in = || self.capture(&["whoami", "--json"]).0;
        if logged_in() {
            return Ok(());
        }
        if !interactive() {
            return Err(
                "not logged in to Cloudflare -- run `kb remind push deploy` in a terminal (or \
                        `wrangler login` first)"
                    .into(),
            );
        }
        println!("Logging in to Cloudflare...");
        self.stream(&["login"], "wrangler login")?;
        match logged_in() {
            true => Ok(()),
            false => Err("still not logged in to Cloudflare".into()),
        }
    }

    /// The id of the account's database, if it has one.
    fn find_database(&self) -> Option<String> {
        let (ok, out) = self.capture(&["d1", "list", "--json"]);
        let list = json_from(&out).filter(|_| ok)?;
        let database = list.as_array()?.iter().find(|db| db["name"] == DB_NAME)?;
        let id = ["uuid", "id", "database_id"]
            .iter()
            .find_map(|key| database[*key].as_str().filter(|v| !v.is_empty()));
        id.map(str::to_string)
    }

    fn ensure_database(&self) -> Result<(), String> {
        let config = self.dest.join("wrangler.jsonc");
        if database_id(&config).is_some() {
            return Ok(());
        }
        let mut id = self.find_database();
        if id.is_none() {
            self.stream(&["d1", "create", DB_NAME], "creating the D1 database")?;
            id = self.find_database();
        }
        let shown = config.display();
        let Some(id) = id else {
            return Err(format!(
                "couldn't find the id of the '{DB_NAME}' D1 database -- add it to {shown} as \"database_id\" (see \
                 `wrangler d1 list`) and run this again"
            ));
        };
        match set_database_id(&config, &id)? {
            true => Ok(()),
            false => Err(format!(
                "couldn't add the D1 database id to {shown} -- add \"database_id\": \"{id}\" to its d1_databases \
                 entry and run this again"
            )),
        }
    }

    /// `wrangler deploy`, sending the secrets along on a first deploy. Returns its output.
    fn deploy(&self, secrets: Option<&Map<String, Value>>) -> Result<String, String> {
        let mut argv = self.argv(&["deploy"]);
        let folder = std::env::temp_dir().join(format!("kb-secrets-{}", std::process::id()));
        let file = folder.join("secrets.json");
        let path = file.to_string_lossy().into_owned();
        let done = (|| {
            if let Some(secrets) = secrets {
                private_folder(&folder)?;
                std::fs::write(&file, Value::Object(secrets.clone()).to_string())?;
                argv.extend(["--secrets-file", &path]);
            }
            tee(command(self.dest, &argv))
        })();
        let _ = std::fs::remove_dir_all(&folder);
        let (status, output) = done.map_err(|error| format!("wrangler deploy failed: {error}"))?;
        must(status, "wrangler deploy")?;
        let colours = Regex::new("\x1b\\[[0-9;?]*[A-Za-z]").map_err(|error| error.to_string())?;
        Ok(colours
            .replace_all(&String::from_utf8_lossy(&output), "")
            .into_owned())
    }
}

/// A new folder only this user can open. Fails if it is already there.
fn private_folder(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// The Worker's secrets, made by its own script: Node has the cryptography for them.
fn secrets(dest: &Path) -> Result<Map<String, Value>, String> {
    let (ok, out) = capture(dest, &["node", "scripts/gen-keys.mjs"]);
    let found: Map<String, Value> = out
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| {
            !key.is_empty() && key.chars().all(|c| c.is_ascii_uppercase() || c == '_')
        })
        .map(|(key, value)| (key.to_string(), value.into()))
        .collect();
    match ok && found.contains_key("SYNC_TOKEN") && found.contains_key("SUBSCRIBE_TOKEN") {
        true => Ok(found),
        false => Err("couldn't generate the Worker's keys".into()),
    }
}

fn worker_url(output: &str) -> Result<String, String> {
    if let Some(url) = found_url(output) {
        return Ok(url);
    }
    print!("Couldn't read the Worker's URL from wrangler's output. Paste it: ");
    let url = read_line().trim_end_matches('/').to_string();
    match remind_push::valid_url(&url) {
        true => Ok(url),
        false => Err("no Worker URL -- run `kb remind push setup <url>` once you have it".into()),
    }
}

/// One trimmed line typed, after anything already printed.
pub fn read_line() -> String {
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_string()
}

fn go(dest: &Path, configured: bool) -> Result<(), String> {
    let (install, prefix) = tools()?;
    println!(
        "Worker source: {}",
        init(Some(&dest.to_string_lossy()))?.display()
    );
    let wrangler = Wrangler { dest, prefix };
    stream(dest, install, "installing the Worker's dependencies")?;
    wrangler.log_in()?;
    wrangler.ensure_database()?;
    wrangler.stream(
        &["d1", "migrations", "apply", DB_NAME, "--remote"],
        "applying migrations",
    )?;

    let secrets = match configured {
        true => None,
        false => Some(secrets(dest)?),
    };
    let output = wrangler.deploy(secrets.as_ref())?;
    std::fs::write(dest.join(DEPLOYED), source_hash() + "\n").map_err(|error| error.to_string())?;

    let Some(secrets) = secrets else {
        println!(
            "{}",
            remind_push::status().unwrap_or_else(|message| message)
        );
        return Ok(());
    };
    let url = worker_url(&output)?;
    let secret = |key: &str| secrets[key].as_str().unwrap_or_default().to_string();
    let token = secret("SYNC_TOKEN");
    remind_push::save_settings(&url, &token)?;
    // a new workers.dev address can take a few seconds to answer
    let mut live = remind_push::verify(&url, &token);
    for _ in 1..6 {
        if live.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
        live = remind_push::verify(&url, &token);
    }
    println!("Phone reminders are deployed: {url}");
    if let Err(message) = live {
        println!("note: the Worker isn't answering yet ({message}) -- `kb remind push status` checks again");
    }
    println!(
        "On your Android phone, open {url}, enter this phone token and tap Enable notifications. kb doesn't keep it, \
         so save it somewhere:\n\n    {}\n\nThen `kb remind test` sends a test push. (A phone that was subscribed to \
         an earlier deploy of this Worker needs to enable notifications again.)",
        secret("SUBSCRIBE_TOKEN")
    );
    Ok(())
}

/// Deploy the Worker, or update it when kb already points at one. With `ask` (from `kb update`)
/// an update happens only if the source changed, and a first setup is offered, once.
pub fn deploy(ask: bool) -> Result<(), String> {
    let configured = remind_push::settings().is_some();
    let dest = worker_dir();
    if ask && configured {
        let deployed = std::fs::read_to_string(dest.join(DEPLOYED)).unwrap_or_default();
        if deployed.trim() == source_hash() {
            return Ok(());
        }
        println!("The phone-reminder Worker has a new version -- updating it on Cloudflare.");
    } else if ask {
        if remind_push::offer_declined() {
            return Ok(());
        }
        let yes = std::io::stdin().is_terminal()
            && {
                print!(
                "Set up phone reminders? This deploys a small Worker to your Cloudflare account (needs Node and a \
                 login). [y/N] "
            );
                read_line().to_lowercase().starts_with('y')
            };
        if !yes {
            remind_push::decline_offer()?;
            println!("ok -- `kb remind push deploy` sets it up any time");
            return Ok(());
        }
    }
    go(&dest, configured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_past_the_banner() {
        assert_eq!(
            json_from("[wrangler] hi {\n[{\"a\": 1}] bye"),
            Some(serde_json::json!([{"a": 1}]))
        );
        assert_eq!(json_from("nothing"), None);
    }

    #[test]
    fn finds_the_workers_dev_address() {
        let out = "Uploaded\n  \u{1b}[1mhttps://kb-push.me-1.workers.dev\u{1b}[0m\n";
        assert_eq!(
            found_url(out).as_deref(),
            Some("https://kb-push.me-1.workers.dev")
        );
        assert_eq!(found_url("https://example.com"), None);
    }
}
