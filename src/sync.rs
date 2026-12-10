//! Mirroring items from other places into sources/.
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime, TimeDelta, Timelike};
use regex::Regex;
use serde_json::{json, Map, Value};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{frontmatter, modify, new, repo, settings};

/// The sources, in the order `kb sync all` runs them.
pub const SOURCES: [&str; 4] = ["beads", "github", "gitlab", "memos"];

/// Whether a source takes its credentials from the environment, so may need sops.
pub fn uses_sops(source: &str) -> bool {
    source != "beads"
}

/// `stamp` two seconds earlier, so same-second updates are not missed; unreadable ones unchanged.
fn lookback(stamp: &str) -> String {
    let back = TimeDelta::seconds(2);
    let clock = |nanos: u32| {
        if nanos == 0 {
            "%Y-%m-%dT%H:%M:%S"
        } else {
            "%Y-%m-%dT%H:%M:%S%.6f"
        }
    };
    if let Ok(time) = DateTime::parse_from_rfc3339(stamp) {
        let time = time - back;
        let out = time
            .format(&format!("{}%:z", clock(time.nanosecond())))
            .to_string();
        return match out.strip_suffix("+00:00") {
            Some(utc) if stamp.ends_with('Z') => format!("{utc}Z"),
            _ => out,
        };
    }
    match stamp.parse::<NaiveDateTime>() {
        Ok(time) => {
            let time = time - back;
            time.format(clock(time.nanosecond())).to_string()
        }
        Err(_) => stamp.to_string(),
    }
}

fn now() -> String {
    repo::now_iso()
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str().filter(|text| !text.is_empty())
}

/// A number or string from an API, as text.
pub fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

// --------------------------------------------------------------------------- the mirrors

fn set_mode(path: &Path, writable: bool) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if writable { 0o644 } else { 0o444 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let mut permissions = std::fs::metadata(path)?.permissions();
        permissions.set_readonly(!writable);
        std::fs::set_permissions(path, permissions)
    }
}

fn write(path: &Path, fields: &Map<String, Value>, body: &str) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(io)?;
    modify::write(path, fields, body)
}

/// A file left read-only: a local edit would be overwritten by the next sync.
fn write_readonly(path: &Path, fields: &Map<String, Value>, body: &str) -> Result<(), String> {
    if path.exists() {
        set_mode(path, true).map_err(io)?;
    }
    write(path, fields, body)?;
    set_mode(path, false).map_err(io)
}

fn read(path: &Path) -> Result<(Map<String, Value>, String), String> {
    let text = repo::read_text(path).map_err(io)?;
    frontmatter::parse(&text).map_err(String::from)
}

/// source_id -> file, for everything already synced from `source`.
pub fn mirrors(root: &Path, source: &str) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    let mut pending = vec![root.join("sources").join(source)];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                if let Some(id) = read(&path)
                    .ok()
                    .and_then(|(f, _)| f.get("source_id").map(plain))
                {
                    found.insert(id, path);
                }
            }
        }
    }
    found
}

fn new_id(taken: &mut HashSet<String>) -> String {
    let id = new::free_id(&Local::now().format("%Y-%m-%d-%H%M").to_string(), taken);
    taken.insert(id.clone());
    id
}

#[derive(Default)]
struct Counts {
    added: usize,
    updated: usize,
}

struct Item {
    source_id: String,
    title: String,
    content: String,
    created: String,
    updated: String,
}

fn source_fields(id: &str, source: &str, item: &Item, tags: &Value) -> Map<String, Value> {
    let fields = json!({"id": id, "created": item.created, "updated": item.updated, "type": "source",
                        "extension": "source", "source": source, "source_id": item.source_id, "tags": tags,
                        "links": [], "title": item.title});
    fields.as_object().cloned().unwrap_or_default()
}

/// The inbox copy of a new mirror, for triage: (path, frontmatter, body).
fn stub(
    root: &Path,
    mut fields: Map<String, Value>,
    id: &str,
    from: &str,
    mirror: &str,
    body: &str,
) -> (PathBuf, Map<String, Value>, String) {
    fields.insert("id".into(), id.into());
    fields.insert("type".into(), "inbox".into());
    fields.insert("extension".into(), "inbox".into());
    fields.insert("links".into(), json!([mirror]));
    let text = format!("Synced from {from} (see [{mirror}]).\n\n{body}");
    (root.join("inbox").join(format!("{id}.md")), fields, text)
}

/// What one fetch of issues or beads brought back.
struct Batch {
    source: &'static str,
    label: &'static str,
    noun: &'static str,
    /// each with the `updated_at` the cursor moves to
    items: Vec<(Item, Value)>,
    inbox: bool,
    cursor_key: &'static str,
    since: Option<String>,
}

/// Write the issues, then move the cursor, only if all of them were written.
fn mirror_issues(root: &Path, batch: Batch) -> Result<(), String> {
    let Batch {
        source,
        label,
        noun,
        items,
        inbox,
        cursor_key,
        since,
    } = batch;
    if items.is_empty() {
        println!("sync_{source}: no new/updated {noun}s");
        return Ok(());
    }
    let (mut existing, mut taken) = (mirrors(root, source), repo::ids(root));
    let mut counts = Counts::default();
    let mut last = since.map_or(Value::Null, Value::from);
    for (item, updated_at) in items {
        let failed = |why: String| {
            format!(
                "failed writing {noun} '{}': {why} (cursor not advanced)",
                item.title
            )
        };
        if let Some(path) = existing.get(&item.source_id) {
            let (mut fields, _) = read(path).map_err(failed)?;
            let same = fields.get("updated").and_then(Value::as_str) == Some(item.updated.as_str())
                && fields.get("title").and_then(Value::as_str) == Some(item.title.as_str());
            if !same {
                fields.insert("updated".into(), item.updated.clone().into());
                fields.insert("title".into(), item.title.clone().into());
                write(path, &fields, &item.content).map_err(failed)?;
                counts.updated += 1;
            }
        } else {
            let id = new_id(&mut taken);
            let fields = source_fields(&id, source, &item, &json!([]));
            let path = root.join("sources").join(source).join(format!("{id}.md"));
            write(&path, &fields, &item.content).map_err(failed)?;
            existing.insert(item.source_id.clone(), path);
            if inbox {
                let (path, fields, text) =
                    stub(root, fields, &new_id(&mut taken), label, &id, &item.content);
                write(&path, &fields, &text).map_err(failed)?;
            }
            counts.added += 1;
        }
        if !updated_at.is_null() && updated_at != "" {
            last = updated_at;
        }
    }
    save_cursor(root, source, cursor_key, last.clone())?;
    let last = if last.is_null() {
        "None".into()
    } else {
        plain(&last)
    };
    println!(
        "sync_{source}: {} new, {} updated, cursor advanced to {last}",
        counts.added, counts.updated
    );
    Ok(())
}

// --------------------------------------------------------------------------- cursors

pub fn cursors(root: &Path) -> Result<Map<String, Value>, String> {
    let path = root.join(".pkb/cursors.json");
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = std::fs::read_to_string(&path).map_err(io)?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn cursor(root: &Path, source: &str, key: &str) -> Result<Option<String>, String> {
    let all = cursors(root)?;
    Ok(all
        .get(source)
        .and_then(|c| c[key].as_str())
        .filter(|c| !c.is_empty())
        .map(String::from))
}

fn save_cursor(root: &Path, source: &str, key: &str, value: Value) -> Result<(), String> {
    let mut all = cursors(root)?;
    let entry = all.entry(source).or_insert_with(|| json!({}));
    entry[key] = value;
    all.sort_keys();
    let text = serde_json::to_string_pretty(&all).map_err(|error| error.to_string())?;
    let path = root.join(".pkb/cursors.json");
    let temp = path.with_extension("json.tmp");
    std::fs::create_dir_all(root.join(".pkb")).map_err(io)?;
    std::fs::write(&temp, text + "\n").map_err(io)?;
    std::fs::rename(&temp, &path).map_err(io)
}

// --------------------------------------------------------------------------- command line tools

enum ToolError {
    Missing,
    TimedOut,
    Failed(String),
}

/// A tool's stdout, giving it 30 seconds.
fn tool(command: &mut Command) -> Result<String, ToolError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|_| ToolError::Missing)?;
    // read as it runs: a full pipe would stall it
    fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ToolError::TimedOut);
            }
        }
    };
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    match status.success() {
        true => Ok(out),
        false => Err(ToolError::Failed(err.trim().to_string())),
    }
}

/// Percent-encoding as Python's `quote`, leaving `safe` characters as they are.
fn quote(text: &str, safe: &str) -> String {
    text.bytes()
        .map(|b| {
            let plain =
                b.is_ascii_alphanumeric() || b"_.-~".contains(&b) || safe.as_bytes().contains(&b);
            if plain {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

struct Forge {
    source: &'static str,
    label: &'static str,
    tool: &'static str,
    id: &'static str,
    body: &'static str,
    url: &'static str,
    mark: char,
}

const GITHUB: Forge = Forge {
    source: "github",
    label: "GitHub",
    tool: "gh",
    id: "number",
    body: "body",
    url: "html_url",
    mark: '#',
};
const GITLAB: Forge = Forge {
    source: "gitlab",
    label: "GitLab",
    tool: "glab",
    id: "iid",
    body: "description",
    url: "web_url",
    mark: '!',
};

/// Issues from GitHub or GitLab, through their own command line tools.
fn forge(root: &Path, forge: &Forge, project: &str, inbox: bool) -> Result<(), String> {
    let since = cursor(root, forge.source, "last_updated_after")?;
    let github = forge.source == "github";
    let (path, scope, since_key) = match github {
        true => (
            format!("repos/{project}/issues"),
            ["state=all", "sort=updated", "direction=asc"],
            "since",
        ),
        false => {
            let path = format!("projects/{}/issues", quote(project, ""));
            (
                path,
                ["scope=all", "order_by=updated_at", "sort=asc"],
                "updated_after",
            )
        }
    };
    let mut command = Command::new(forge.tool);
    command.args(["api", &path, "-X", "GET"]);
    for field in scope.into_iter().chain(["per_page=100"]) {
        command.args(["-f", field]);
    }
    if let Some(since) = &since {
        command.args(["-f", &format!("{since_key}={}", lookback(since))]);
    }
    let name = forge.tool;
    let output = tool(&mut command).map_err(|error| match error {
        ToolError::Missing => format!("{name} CLI not found on PATH"),
        ToolError::TimedOut => format!("{name} api call timed out"),
        ToolError::Failed(why) => format!("{name} api failed: {why}"),
    })?;
    let issues: Vec<Value> = serde_json::from_str(&output)
        .map_err(|error| format!("unexpected {name} api response: {error}"))?;
    let items = issues
        .iter()
        // GitHub's issues include pull requests
        .filter(|issue| !(github && issue.get("pull_request").is_some()))
        .map(|issue| {
            let source_id = plain(&issue[forge.id]);
            let created = text(issue, "created_at").map_or_else(now, String::from);
            let body = text(issue, forge.body).unwrap_or_default();
            let content = match text(issue, forge.url) {
                Some(url) => format!("{body}\n\n[{} issue]({url})\n", forge.label),
                None => body.to_string(),
            };
            let item = Item {
                title: text(issue, "title")
                    .map_or_else(|| format!("issue {}{source_id}", forge.mark), String::from),
                updated: text(issue, "updated_at").map_or_else(|| created.clone(), String::from),
                source_id,
                content,
                created,
            };
            (item, issue["updated_at"].clone())
        })
        .collect();
    let batch = Batch {
        source: forge.source,
        label: forge.label,
        noun: "issue",
        items,
        inbox,
        cursor_key: "last_updated_after",
        since,
    };
    mirror_issues(root, batch)
}

fn beads(root: &Path, config: &Value) -> Result<(), String> {
    let cli = text(config, "cli").unwrap_or("bd");
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let global = set("PKB_BEADS_GLOBAL").is_some();
    let since = cursor(root, "beads", "last_timestamp")?;
    let mut command = Command::new(cli);
    command.args(["list", "--json", "--all", "--limit", "0"]);
    // bd's own search from the current directory could find another store
    match set("PKB_BEADS_DIR") {
        Some(directory) => {
            command.arg("-C").arg(directory);
        }
        None if global => {
            command.arg("--global");
        }
        None => {
            command.arg("-C").arg(root);
        }
    }
    if let Some(since) = &since {
        command.args(["--updated-after", &lookback(since)]);
    }
    let output = tool(&mut command).map_err(|error| match error {
        ToolError::Missing => format!("'{cli}' CLI not found on PATH"),
        ToolError::TimedOut => format!("'{cli}' call timed out"),
        ToolError::Failed(why) => format!("'{cli}' failed: {why}"),
    })?;
    let data: Value = serde_json::from_str(&output)
        .map_err(|error| format!("unexpected '{cli}' output: {error}"))?;
    let list = if data.is_array() {
        &data
    } else {
        &data["beads"]
    };
    let mut beads: Vec<Value> = list.as_array().cloned().unwrap_or_default();
    beads.sort_by_key(|bead| {
        plain(
            &bead[if text(bead, "updated_at").is_some() {
                "updated_at"
            } else {
                "id"
            }],
        )
    });
    let items = beads
        .iter()
        .map(|bead| {
            let source_id = plain(&bead["id"]);
            let created = text(bead, "created_at").map_or_else(now, String::from);
            let title = text(bead, "title").or_else(|| text(bead, "summary"));
            let item = Item {
                title: title.map_or_else(|| format!("bead {source_id}"), String::from),
                content: text(bead, "description")
                    .or_else(|| text(bead, "body"))
                    .unwrap_or_default()
                    .into(),
                updated: text(bead, "updated_at").map_or_else(|| created.clone(), String::from),
                source_id,
                created,
            };
            (item, bead["updated_at"].clone())
        })
        .collect();
    let inbox = config["inbox_all"] == true;
    let batch = Batch {
        source: "beads",
        label: "beads",
        noun: "bead",
        items,
        inbox,
        cursor_key: "last_timestamp",
        since,
    };
    mirror_issues(root, batch)
}

// --------------------------------------------------------------------------- memos

fn agent() -> ureq::Agent {
    // the operating system verifies certificates, as behind a TLS-inspecting proxy it must
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("pkb-cli")
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, token: Option<&str>, what: &str) -> Result<Vec<u8>, String> {
    let mut request = agent.get(url);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let failed = |error: ureq::Error| match error {
        ureq::Error::StatusCode(code) => {
            format!("{what} auth/HTTP error ({code}): HTTP Error {code}")
        }
        error => format!("failed to reach {what}: {error}"),
    };
    let mut response = request.call().map_err(failed)?;
    // attachments can be videos, past the default limit
    response
        .body_mut()
        .with_config()
        .limit(u64::MAX)
        .read_to_vec()
        .map_err(failed)
}

fn last_part(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or_default()
}

/// A file name for an attachment that cannot leave its folder.
fn safe_filename(attachment: &Value) -> String {
    let unsafe_characters = Regex::new(r"[^A-Za-z0-9._-]+").expect("a valid pattern");
    let name = last_part(attachment["filename"].as_str().unwrap_or_default());
    let name = unsafe_characters.replace_all(name, "_");
    let name = match name.trim_matches(['.', '_']) {
        "" => "attachment",
        name => name,
    };
    match last_part(attachment["name"].as_str().unwrap_or_default()) {
        "" => name.to_string(),
        id => format!("{id}-{name}"),
    }
}

struct Memos {
    agent: ureq::Agent,
    base: String,
    token: String,
}

impl Memos {
    /// Download what is not on disk yet, and the markdown that shows it all.
    fn attachments(&self, root: &Path, entry: &str, memo: &Value) -> Result<String, String> {
        let mut lines = Vec::new();
        for attachment in memo["attachments"].as_array().into_iter().flatten() {
            let folder = root.join("sources/memos/assets").join(entry);
            std::fs::create_dir_all(&folder).map_err(io)?;
            let filename = safe_filename(attachment);
            let target = folder.join(&filename);
            if !target.exists() {
                let name = attachment["name"].as_str().unwrap_or_default();
                let what = format!("attachment {name}");
                let bytes = match text(attachment, "externalLink") {
                    Some(link) => get(&self.agent, link, None, &what)?,
                    None => {
                        let file = quote(attachment["filename"].as_str().unwrap_or_default(), "/");
                        let url = format!("{}/file/{name}/{file}", self.base);
                        get(&self.agent, &url, Some(&self.token), &what)?
                    }
                };
                let temp = folder.join(format!("{filename}.tmp"));
                std::fs::write(&temp, bytes).map_err(io)?;
                std::fs::rename(&temp, &target).map_err(io)?;
            }
            // from the repo's root: the same text is copied into inbox/
            let url = format!("/sources/memos/assets/{entry}/{filename}");
            let kind = attachment["type"].as_str().unwrap_or_default();
            let embed = if kind.starts_with("image/") || kind.starts_with("video/") {
                "!"
            } else {
                ""
            };
            lines.push(format!("{embed}[{filename}]({url})"));
        }
        Ok(lines.join("\n"))
    }

    fn fetch(&self, since: Option<&str>) -> Result<Vec<Value>, String> {
        let mut memos: Vec<Value> = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut query = vec![
                ("pageSize", "100".to_string()),
                ("orderBy", "update_time asc".to_string()),
            ];
            if let Some(since) = since {
                query.push((
                    "filter",
                    format!("updated_ts > timestamp(\"{}\")", lookback(since)),
                ));
            }
            if let Some(page) = &page {
                query.push(("pageToken", page.clone()));
            }
            let query: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{k}={}", quote(v, " ").replace(' ', "+")))
                .collect();
            let url = format!("{}/api/v1/memos?{}", self.base, query.join("&"));
            let what = format!("memos API at {url}");
            let bytes = get(&self.agent, &url, Some(&self.token), &what)?;
            let data: Value =
                serde_json::from_slice(&bytes).map_err(|error| format!("{what}: {error}"))?;
            memos.extend(data["memos"].as_array().cloned().unwrap_or_default());
            page = text(&data, "nextPageToken").map(String::from);
            if page.is_none() {
                break;
            }
        }
        memos.sort_by_key(|memo| memo["updateTime"].as_str().unwrap_or_default().to_string());
        Ok(memos)
    }

    /// Mirror one memo: Some(true) if new, Some(false) if updated, None if unchanged.
    fn write(
        &self,
        root: &Path,
        memo: &Value,
        existing: &mut HashMap<String, PathBuf>,
        taken: &mut HashSet<String>,
        threshold: Option<u64>,
    ) -> Result<Option<bool>, String> {
        let source_id = last_part(memo["name"].as_str().unwrap_or_default()).to_string();
        if source_id.is_empty() {
            return Ok(None);
        }
        let created = text(memo, "createTime").map_or_else(now, String::from);
        let raw = memo["content"].as_str().unwrap_or_default();
        let first: String = raw
            .trim()
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(80)
            .collect();
        let item = Item {
            title: if first.is_empty() {
                format!("memo {source_id}")
            } else {
                first
            },
            updated: text(memo, "updateTime").map_or_else(|| created.clone(), String::from),
            content: String::new(),
            created,
            source_id: source_id.clone(),
        };
        let tags = if memo["tags"].is_array() {
            memo["tags"].clone()
        } else {
            json!([])
        };
        let content = |entry: &str| -> Result<String, String> {
            let attachments = self.attachments(root, entry, memo)?;
            let mut parts: Vec<String> = [raw, &attachments]
                .iter()
                .filter(|p| !p.is_empty())
                .map(|p| p.to_string())
                .collect();
            parts.push(format!("[Memo]({}/memos/{source_id})\n", self.base));
            Ok(parts.join("\n\n"))
        };

        if let Some(path) = existing.get(&source_id) {
            let (mut fields, old) = read(path)?;
            let content = content(fields.get("id").and_then(Value::as_str).unwrap_or_default())?;
            // compared as rendered too: how attachments are shown can change between versions
            let same = fields.get("updated").and_then(Value::as_str) == Some(item.updated.as_str())
                && fields.get("title").and_then(Value::as_str) == Some(item.title.as_str())
                && content == old.trim_start_matches('\n');
            if same {
                return Ok(None);
            }
            fields.insert("updated".into(), item.updated.into());
            fields.insert("title".into(), item.title.into());
            fields.insert("tags".into(), tags);
            write_readonly(path, &fields, &content)?;
            return Ok(Some(false));
        }

        let id = new_id(taken);
        let fields = source_fields(&id, "memos", &item, &tags);
        let content = content(&id)?;
        let path = root.join("sources/memos").join(format!("{id}.md"));
        write_readonly(&path, &fields, &content)?;
        existing.insert(source_id, path);
        if threshold.is_some_and(|threshold| raw.chars().count() as u64 >= threshold) {
            let (path, fields, text) = stub(root, fields, &new_id(taken), "memos", &id, &content);
            write_readonly(&path, &fields, &text)?;
        }
        Ok(Some(true))
    }

    fn sync(&self, root: &Path, threshold: Option<u64>) -> Result<(), String> {
        let since = cursor(root, "memos", "last_updated_time")?;
        let memos = self.fetch(since.as_deref())?;
        if memos.is_empty() {
            println!("sync_memos: no new memos");
            return Ok(());
        }
        let (mut existing, mut taken) = (mirrors(root, "memos"), repo::ids(root));
        let mut counts = Counts::default();
        let mut last = since;
        for memo in &memos {
            let done = self.write(root, memo, &mut existing, &mut taken, threshold);
            let name = last_part(memo["name"].as_str().unwrap_or_default());
            match done
                .map_err(|why| format!("failed writing memo {name}: {why} (cursor not advanced)"))?
            {
                Some(true) => counts.added += 1,
                Some(false) => counts.updated += 1,
                None => {}
            }
            last = text(memo, "updateTime").map(String::from).or(last);
        }
        save_cursor(root, "memos", "last_updated_time", last.clone().into())?;
        let last = last.unwrap_or_else(|| "None".into());
        println!(
            "sync_memos: {} new, {} updated, cursor advanced to {last}",
            counts.added, counts.updated
        );
        Ok(())
    }
}

/// For a source with none of its settings: a note under `kb sync all`, else an error.
fn not_configured(message: String) -> Result<(), String> {
    if std::env::var_os("PKB_SYNC_ALL").is_some_and(|value| !value.is_empty()) {
        println!("skipped, not configured: {message}");
        return Ok(());
    }
    Err(message)
}

/// Sync one source in this process, with the environment it was given.
pub fn run(root: &Path, source: &str) -> Result<(), String> {
    let settings = settings::load(root);
    let config = &settings["sync"][source];
    let name = |key: &str| config[key].as_str().unwrap_or_default().to_string();
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    match source {
        "beads" => beads(root, config),
        "github" => {
            let variable = name("repo_env");
            match env(&variable) {
                Some(repo) => forge(root, &GITHUB, &repo, config["inbox_all_issues"] == true),
                None => not_configured(format!(
                    "missing GitHub repo: set ${variable} in the environment (owner/repo)"
                )),
            }
        }
        "gitlab" => {
            let variable = name("project_env");
            match env(&variable) {
                Some(project) => forge(root, &GITLAB, &project, config["inbox_all_issues"] == true),
                None => not_configured(format!(
                    "missing GitLab project: set ${variable} in the environment"
                )),
            }
        }
        _ => {
            let (url, token) = (name("base_url_env"), name("token_env"));
            let missing =
                format!("missing memos credentials: set ${url} and ${token} in the environment");
            match (env(&url), env(&token)) {
                (Some(base), Some(token)) => {
                    let memos = Memos {
                        agent: agent(),
                        base: base.trim_end_matches('/').into(),
                        token,
                    };
                    memos.sync(root, config["inbox_min_length"].as_u64())
                }
                // only one of the two is a broken setup, not an unused source
                (None, None) => not_configured(missing),
                _ => Err(missing),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewinds_a_cursor() {
        assert_eq!(lookback("2026-01-02T00:00:00Z"), "2026-01-01T23:59:58Z");
        assert_eq!(
            lookback("2026-01-02T10:00:03.500000+02:00"),
            "2026-01-02T10:00:01.500000+02:00"
        );
        assert_eq!(lookback("2026-01-02T10:00:03"), "2026-01-02T10:00:01");
        assert_eq!(lookback("yesterday"), "yesterday");
    }
}
