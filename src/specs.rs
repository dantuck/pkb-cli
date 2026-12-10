//! Specs and decision records: markdown with a small frontmatter under docs/ in a code project.
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};

use crate::{config, folders, frontmatter, modify, new, repo, todos};

const SPEC_TEMPLATE: &str = r#"# {title}

## Problem

What is wrong or missing today, and for whom? Link the explanation/ page if one exists.

## Goals

-

## Non-goals

-

## Requirements

Each requirement is testable. State how you will know it is met.

- R1:
  - Accept:

## Design

The approach, and what you rejected. Record big choices as ADRs (`kb adr new`).

## Tasks

Small, ordered, each finishable in one sitting. `kb spec task <id> T1` ticks one off; ids (T1, T2, ...) are assigned on first use and never change.

- [ ]

## Open questions

-
"#;

const ADR_TEMPLATE: &str = r#"# {title}

## Context

What forces are at play? What is the decision about?

## Decision

What we will do.

## Consequences

What gets easier, what gets harder, what we now owe.

## Alternatives considered

-
"#;

const PROBLEM_PROMPT: &str =
    r#"What is wrong or missing today, and for whom? Link the explanation/ page if one exists."#;

pub struct Kind {
    pub name: &'static str,
    folder: &'static str,
    statuses: &'static [&'static str],
    /// statuses that must be walked in order
    flow: &'static [&'static str],
    template: &'static str,
}

pub const SPEC: Kind = Kind {
    name: "spec",
    folder: "specs",
    statuses: &[
        "draft",
        "approved",
        "implementing",
        "done",
        "superseded",
        "abandoned",
    ],
    flow: &["draft", "approved", "implementing", "done"],
    template: SPEC_TEMPLATE,
};

pub const ADR: Kind = Kind {
    name: "adr",
    folder: "decisions",
    statuses: &["proposed", "accepted", "deprecated", "superseded"],
    flow: &[],
    template: ADR_TEMPLATE,
};

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

/// The nearest folder up from `start` holding .git, else one that looks like a project, else `start`.
pub fn project_root(start: Option<&str>) -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    let start = folders::normalize(&here.join(start.unwrap_or_default()));
    let nearest = |marks: &[&str]| {
        let holds = |dir: &&Path| marks.iter().any(|mark| dir.join(mark).exists());
        start.ancestors().find(holds).map(Path::to_path_buf)
    };
    nearest(&[".git"])
        .or_else(|| nearest(&["docs/specs", "AGENTS.md", "CLAUDE.md"]))
        .unwrap_or(start)
}

// --------------------------------------------------------------------------- tasks

#[derive(Debug, PartialEq)]
struct Task {
    line: usize,
    indent: String,
    done: bool,
    id: String,
    text: String,
    bd: Option<String>,
}

fn number(id: &str) -> u32 {
    id.trim_start_matches('T').parse().unwrap_or(0)
}

/// The checkboxes under "## Tasks" (all of them if there is no such heading). Ones without a
/// "T<n>:" get the next free ids in order.
fn parse_tasks(body: &str) -> Vec<Task> {
    let checkbox = pattern(r"^(\s*)- \[([ xX])\] ?(.*)$");
    let identified = pattern(r"^(T\d+):\s*(.*)$");
    let linked = pattern(r"\s*\[bd:([^\]\s]+)\]\s*$");
    let heading = |line: &str| line.trim().to_lowercase() == "## tasks";
    let has_heading = body.split('\n').any(heading);
    let mut in_tasks = false;
    let mut tasks = Vec::new();
    for (index, line) in body.split('\n').enumerate() {
        if line.starts_with("## ") {
            in_tasks = heading(line);
        }
        let Some(found) = checkbox.captures(line).filter(|_| in_tasks || !has_heading) else {
            continue;
        };
        let mut text = found[3].trim();
        let mut bd = None;
        if let Some(link) = linked.captures(text) {
            bd = Some(link[1].to_string());
            text = text[..link.get(0).map_or(0, |whole| whole.start())].trim();
        }
        let (id, text) = match identified.captures(text) {
            Some(parts) => (parts[1].to_string(), parts[2].trim().to_string()),
            None => (String::new(), text.to_string()),
        };
        if !text.is_empty() {
            let done = &found[2] != " ";
            tasks.push(Task {
                line: index,
                indent: found[1].to_string(),
                done,
                id,
                text,
                bd,
            });
        }
    }
    let highest = tasks.iter().map(|t| number(&t.id)).max().unwrap_or(0);
    for (next, task) in (highest + 1..).zip(tasks.iter_mut().filter(|t| t.id.is_empty())) {
        task.id = format!("T{next}");
    }
    tasks
}

/// `body` with each task's line rewritten from it.
fn render_tasks(body: &str, tasks: &[Task]) -> String {
    let mut lines: Vec<String> = body.split('\n').map(String::from).collect();
    for t in tasks {
        let mark = if t.done { 'x' } else { ' ' };
        let link =
            t.bd.as_ref()
                .map_or_else(String::new, |bd| format!(" [bd:{bd}]"));
        lines[t.line] = format!("{}- [{mark}] {}: {}{link}", t.indent, t.id, t.text);
    }
    lines.join("\n")
}

fn progress(tasks: &[Task]) -> (usize, usize) {
    (tasks.iter().filter(|t| t.done).count(), tasks.len())
}

fn progress_json(tasks: &[Task]) -> Value {
    let (done, total) = progress(tasks);
    json!({"done": done, "total": total})
}

/// The lines under "## Requirements", up to the next heading of that level.
fn requirements(body: &str) -> String {
    let lines = body
        .split('\n')
        .skip_while(|line| *line != "## Requirements")
        .skip(1);
    lines
        .take_while(|line| !line.starts_with("## "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What stops a spec being approved.
fn lint(body: &str) -> Vec<&'static str> {
    let requirements = requirements(body);
    let mut problems = Vec::new();
    if !pattern(r"R\d+:[ \t]*\S").is_match(&requirements) {
        problems.push("Requirements has no filled-in 'R<n>: ...' item");
    } else if !pattern(r"Accept:[ \t]*\S").is_match(&requirements) {
        problems.push("no requirement has an 'Accept:' criterion");
    }
    if parse_tasks(body).is_empty() {
        problems.push("Tasks has no checkbox items");
    }
    problems
}

// --------------------------------------------------------------------------- documents

#[derive(Clone)]
pub struct Doc {
    pub id: String,
    title: Value,
    pub status: String,
    path: PathBuf,
    fields: Map<String, Value>,
    body: String,
}

impl Doc {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn load(path: &Path) -> Option<Doc> {
    let (fields, body) = frontmatter::parse(&repo::read_text(path).ok()?).ok()?;
    let text = |key: &str| match fields.get(key) {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };
    let (id, status) = (text("id"), text("status"));
    let title = text("title").into();
    Some(Doc {
        id,
        title,
        status,
        path: path.to_path_buf(),
        fields,
        body,
    })
}

fn directory(root: &Path, kind: &Kind) -> PathBuf {
    root.join("docs").join(kind.folder)
}

fn name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The NNNN-slug.md files of a kind, sorted.
fn paths(root: &Path, kind: &Kind) -> std::io::Result<Vec<PathBuf>> {
    let dir = directory(root, kind);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let numbered = pattern(r"^\d{4}-");
    let date = pattern(r"^\d{4}-\d\d-\d\d-");
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.ends_with(".md") && numbered.is_match(&name) && !date.is_match(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names.into_iter().map(|name| dir.join(name)).collect())
}

fn load_all(paths: &[PathBuf]) -> Vec<Doc> {
    paths
        .iter()
        .filter_map(|path| load(path))
        .filter(|doc| !doc.id.is_empty())
        .collect()
}

pub fn all(root: &Path, kind: &Kind) -> Vec<Doc> {
    load_all(&paths(root, kind).unwrap_or_default())
}

fn next_number(root: &Path, kind: &Kind) -> Result<u32, String> {
    let numbers = paths(root, kind).map_err(io)?;
    Ok(numbers
        .iter()
        .filter_map(|p| name(p).get(..4)?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// What lists and `--json` say about a document.
pub fn summary(root: &Path, doc: &Doc) -> Value {
    let mut out = json!({"id": doc.id, "title": doc.title, "status": doc.status, "path": relative(root, &doc.path)});
    if doc.body.contains("- [") {
        out["tasks"] = progress_json(&parse_tasks(&doc.body));
    }
    out
}

fn next_task(doc: &Doc) -> Value {
    let open = parse_tasks(&doc.body).into_iter().find(|t| !t.done);
    open.map_or(Value::Null, |t| json!({"id": t.id, "text": t.text}))
}

/// The document `3`, `0003` or a unique slug fragment names.
pub fn find(root: &Path, kind: &Kind, reference: &str) -> Result<Doc, String> {
    let reference = reference.trim();
    let mut found = paths(root, kind).map_err(io)?;
    if !reference.is_empty() && reference.bytes().all(|b| b.is_ascii_digit()) {
        let wanted = format!("{reference:0>4}-");
        found.retain(|p| name(p).starts_with(&wanted));
    } else {
        let wanted = reference.to_lowercase();
        found.retain(|p| name(p).to_lowercase().contains(&wanted));
    }
    let mut hits = load_all(&found);
    match hits.len() {
        0 => Err(format!("no {} matches '{reference}'", kind.name)),
        1 => Ok(hits.remove(0)),
        _ => {
            let names: Vec<String> = hits.iter().map(|d| name(&d.path)).collect();
            let same = hits.iter().all(|d| d.id == hits[0].id);
            let fix = if same {
                ", or `renumber` to fix duplicate ids)"
            } else {
                ")"
            };
            Err(format!(
                "'{reference}' is ambiguous: {} (use a longer slug fragment{fix}",
                names.join(", ")
            ))
        }
    }
}

fn write(path: &Path, fields: &Map<String, Value>, body: &str) -> Result<(), String> {
    let head = frontmatter::dump_keys(fields, fields.keys().map(String::as_str));
    std::fs::write(path, format!("{head}\n{}", body.trim_start_matches('\n'))).map_err(io)
}

/// One writer at a time, with the lock file outside the project (where Python kb puts it too).
fn lock(path: &Path) -> Result<std::fs::File, String> {
    let digest = Sha1::digest(folders::normalize(path).to_string_lossy().as_bytes());
    let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    repo::lock(&std::env::temp_dir().join(format!("{name}.lock"))).map_err(io)
}

/// Create the next numbered document. `problem` fills a spec's Problem section.
pub fn create(
    root: &Path,
    kind: &Kind,
    title: &str,
    tags: &str,
    problem: &str,
) -> Result<Value, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("title is empty".into());
    }
    let tags: Vec<&str> = tags
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let usable = pattern(r"^[\w.-]+$");
    let bad: Vec<&str> = tags
        .iter()
        .copied()
        .filter(|t| !usable.is_match(t))
        .collect();
    if !bad.is_empty() {
        return Err(format!(
            "invalid tag(s): {} (letters, digits, '.', '_' and '-' only)",
            bad.join(", ")
        ));
    }
    let dir = directory(root, kind);
    std::fs::create_dir_all(&dir).map_err(io)?;
    let mut number = next_number(root, kind)?;
    let (id, path) = loop {
        let id = format!("{number:04}");
        let path = dir.join(format!("{id}-{}.md", new::slugify(title)));
        match std::fs::File::create_new(&path) {
            Ok(_) => break (id, path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(io(error)),
        }
    };
    let (now, status) = (repo::now_iso(), kind.statuses[0]);
    let fields = json!({"id": id, "title": title, "status": status, "created": now, "updated": now, "tags": tags});
    let mut body = kind.template.replace("{title}", title);
    let problem = problem.trim();
    if !problem.is_empty() {
        // a heading in the text would end the section, or pose as another one
        let escaped = pattern(r"(?m)^#").replace_all(problem, r"\#");
        body = body.replacen(PROBLEM_PROMPT, &escaped, 1);
    }
    write(&path, fields.as_object().unwrap_or(&Map::new()), &body)?;
    Ok(json!({"id": id, "title": title, "status": status, "path": relative(root, &path)}))
}

/// Give one document the next free id. References to the old one are not rewritten.
pub fn renumber(root: &Path, kind: &Kind, reference: &str) -> Result<Value, String> {
    let found = find(root, kind, reference)?;
    let _lock = lock(&found.path)?;
    let mut doc = load(&found.path).unwrap_or(found);
    let id = format!("{:04}", next_number(root, kind)?);
    let old = doc.id.clone();
    let renamed = doc.path.with_file_name(format!(
        "{id}{}",
        name(&doc.path).get(old.len()..).unwrap_or_default()
    ));
    if renamed.exists() {
        return Err(format!("{} already exists", relative(root, &renamed)));
    }
    doc.fields.insert("id".into(), id.clone().into());
    doc.fields.insert("updated".into(), repo::now_iso().into());
    write(&doc.path, &doc.fields, &doc.body)?;
    std::fs::rename(&doc.path, &renamed).map_err(io)?;
    Ok(json!({"id": id, "previous": old, "path": relative(root, &renamed)}))
}

pub struct Change<'a> {
    pub status: &'a str,
    /// with "superseded": the replacement
    pub by: Option<&'a str>,
    pub force: bool,
    /// refuse if the file is no longer the one `show` gave this hash for
    pub expect: Option<&'a str>,
}

fn sha256(path: &Path) -> Result<String, String> {
    Ok(modify::sha256_hex(&std::fs::read(path).map_err(io)?))
}

pub fn set_status(
    root: &Path,
    kind: &Kind,
    reference: &str,
    change: &Change,
) -> Result<Value, String> {
    let found = find(root, kind, reference)?;
    let _lock = lock(&found.path)?;
    if let Some(expect) = change.expect.filter(|hash| !hash.is_empty()) {
        if sha256(&found.path)? != expect {
            return Err("the file changed since it was read; read it again".into());
        }
    }
    let mut doc = load(&found.path).unwrap_or(found);
    let status = change.status;
    if !kind.statuses.contains(&status) {
        let choices = kind.statuses.join(", ");
        return Err(format!(
            "invalid {} status '{status}' (choose: {choices})",
            kind.name
        ));
    }
    let old = doc.status.clone();
    if !change.force && old != status {
        let step = |wanted: &str| kind.flow.iter().position(|s| *s == wanted);
        if let (Some(from), Some(to)) = (step(&old), step(status)) {
            if to > from + 1 {
                let next = kind.flow[from + 1];
                return Err(format!(
                    "cannot go {old} -> {status}; next step is '{next}' (--force to override)"
                ));
            }
        }
        if kind.name == SPEC.name {
            gate(&doc.body, status)
                .map_err(|problem| format!("{problem} (--force to override)"))?;
        }
    }
    if let Some(by) = change
        .by
        .filter(|by| status == "superseded" && !by.is_empty())
    {
        let target = find(root, kind, by)?;
        doc.fields.insert("superseded_by".into(), target.id.into());
    }
    doc.fields.insert("status".into(), status.into());
    doc.fields.insert("updated".into(), repo::now_iso().into());
    if kind.name == SPEC.name {
        // ids that were only generated are written into the file
        doc.body = render_tasks(&doc.body, &parse_tasks(&doc.body));
    }
    write(&doc.path, &doc.fields, &doc.body)?;
    doc.status = status.into();
    let mut out = summary(root, &doc);
    out["previous"] = old.into();
    Ok(out)
}

fn gate(body: &str, status: &str) -> Result<(), String> {
    if matches!(status, "approved" | "implementing") {
        let problems = lint(body);
        if !problems.is_empty() {
            return Err(format!("spec is not ready: {}", problems.join("; ")));
        }
    }
    let (done, total) = progress(&parse_tasks(body));
    if status == "done" && done < total {
        return Err(format!("{} task(s) still unchecked", total - done));
    }
    Ok(())
}

pub fn show(root: &Path, kind: &Kind, reference: &str) -> Result<Value, String> {
    let doc = find(root, kind, reference)?;
    let data = std::fs::read(&doc.path).map_err(io)?;
    let mut out = summary(root, &doc);
    out["content"] = String::from_utf8_lossy(&data).replace("\r\n", "\n").into();
    out["sha256"] = modify::sha256_hex(&data).into();
    Ok(out)
}

/// Implementing specs first, then approved ones, each with its next open task.
pub fn resume(root: &Path) -> Vec<Value> {
    let rank = |status: &str| {
        ["implementing", "approved"]
            .iter()
            .position(|s| *s == status)
    };
    let mut active = all(root, &SPEC);
    active.retain(|doc| rank(&doc.status).is_some());
    active.sort_by_key(|doc| rank(&doc.status));
    active
        .iter()
        .map(|doc| {
            let mut out = summary(root, doc);
            out["next_task"] = next_task(doc);
            out
        })
        .collect()
}

/// The specs of every added folder; what cannot be read is named and does not stop the rest.
pub fn list_everywhere(status: Option<&str>) -> Value {
    let (mut specs, mut problems, mut seen) = (Vec::new(), Vec::new(), Vec::new());
    for folder in folders::list() {
        let mut problem =
            |message: String| problems.push(json!({"project": folder.name, "message": message}));
        if !Path::new(&folder.path).is_dir() {
            problem(format!("folder not found: {}", folder.path));
            continue;
        }
        // where `--dir` would look, so that what is listed can be shown and changed
        let root = project_root(Some(&folder.path));
        let real = folders::real(&root);
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        let found = match paths(&root, &SPEC) {
            Ok(found) => found,
            Err(error) => {
                problem(format!("cannot read its specs: {error}"));
                continue;
            }
        };
        for path in found {
            let Some(doc) = load(&path).filter(|doc| !doc.id.is_empty()) else {
                problem(format!("cannot read {}", relative(&root, &path)));
                continue;
            };
            if status.is_some_and(|wanted| !wanted.is_empty() && doc.status != wanted) {
                continue;
            }
            let mut out = json!({"project": folder.name, "root": root.to_string_lossy()});
            if let (Some(out), Value::Object(fields)) = (out.as_object_mut(), summary(&root, &doc))
            {
                out.extend(fields);
            }
            out["next_task"] = next_task(&doc);
            specs.push(out);
        }
    }
    json!({"specs": specs, "problems": problems})
}

// --------------------------------------------------------------------------- bd

/// Where a project's spec TODOs live: its own beads store if it has one, else the kb data repo.
fn store(root: &Path) -> PathBuf {
    if todos::bd(root, &["where"]).is_ok() {
        return root.to_path_buf();
    }
    repo::find_root(root, &config::home()).unwrap_or_else(|| root.to_path_buf())
}

/// Tick or untick a task. Ticking closes its linked bd issue, if that works.
pub fn set_task(root: &Path, reference: &str, task: &str, undo: bool) -> Result<Value, String> {
    let found = find(root, &SPEC, reference)?;
    let (out, link) = {
        let _lock = lock(&found.path)?;
        let mut doc = load(&found.path).unwrap_or(found);
        let mut tasks = parse_tasks(&doc.body);
        let mut id = task.trim().to_uppercase();
        if !id.starts_with('T') {
            id = format!("T{id}");
        }
        let Some(hit) = tasks.iter().position(|t| t.id == id) else {
            let have: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
            let have = if have.is_empty() {
                "none".into()
            } else {
                have.join(", ")
            };
            return Err(format!("no task {id} in spec {} (have: {have})", doc.id));
        };
        tasks[hit].done = !undo;
        doc.fields.insert("updated".into(), repo::now_iso().into());
        write(&doc.path, &doc.fields, &render_tasks(&doc.body, &tasks))?;
        let hit = &tasks[hit];
        let out = json!({"id": doc.id, "task": id, "text": hit.text, "done": hit.done,
                         "progress": progress_json(&tasks)});
        (out, hit.bd.clone())
    };
    let mut out = out;
    if let Some(bd) = link {
        let action = if undo { "reopen" } else { "close" };
        out["bd_synced"] = todos::bd(&store(root), &[action, &bd]).is_ok().into();
        out["bd"] = bd.into();
    }
    Ok(out)
}

/// The id in `bd create --json`'s answer.
fn issue_id(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let issue = match &value {
        Value::Array(issues) => issues.first()?,
        issue => issue,
    };
    issue
        .get("id")?
        .as_str()
        .filter(|id| !id.is_empty())
        .map(String::from)
}

/// Why `make_todos` stopped.
pub struct Failed {
    pub message: String,
}

/// Create a bd issue for every open task without one, and record it on the task.
pub fn make_todos(root: &Path, reference: &str) -> Result<Value, Failed> {
    let fail = |message: String| Failed { message };
    let found = find(root, &SPEC, reference).map_err(fail)?;
    if !crate::editor::which("bd") {
        return Err(fail("bd (beads) is not installed".into()));
    }
    let store = store(root);
    let _lock = lock(&found.path).map_err(fail)?;
    let mut doc = load(&found.path).unwrap_or(found);
    let mut labels = format!("spec-{}", doc.id);
    if store != root {
        // a shared list, where spec ids repeat between projects
        labels = format!("{},{labels}", name(&folders::normalize(root)));
    }
    let mut tasks = parse_tasks(&doc.body);
    let (mut created, mut failure) = (Vec::new(), None);
    for task in tasks.iter_mut().filter(|t| !t.done && t.bd.is_none()) {
        let title = format!("[{}/{}] {}", doc.id, task.id, task.text);
        let description = format!("{} task {}", relative(root, &doc.path), task.id);
        let todo = todos::NewTodo {
            title: &title,
            description: Some(&description),
            priority: "2",
            kind: "task",
            labels: Some(&labels),
            due: None,
            json: true,
        };
        match todos::create(&store, &todo).map(|answer| issue_id(&answer)) {
            Ok(Some(id)) => {
                created.push(json!({"task": task.id, "bd": id}));
                task.bd = Some(id);
            }
            Ok(None) => failure = Some("bd did not return an issue id".to_string()),
            Err(error) => failure = Some(error),
        }
        if failure.is_some() {
            break;
        }
    }
    if !created.is_empty() {
        doc.fields.insert("updated".into(), repo::now_iso().into());
        write(&doc.path, &doc.fields, &render_tasks(&doc.body, &tasks)).map_err(fail)?;
    }
    match failure {
        Some(why) => Err(fail(format!(
            "{why} ({} issue(s) created before the failure)",
            created.len()
        ))),
        None => Ok(json!({"id": doc.id, "created": created})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_highest_one_and_only_tasks_count() {
        let body =
            "- [ ] outside\n## Tasks\n- [ ] a\n - [X] T4: b [bd:x-1]\n- [ ]\n## Next\n- [ ] no";
        let tasks = parse_tasks(body);
        let got: Vec<_> = tasks
            .iter()
            .map(|t| (t.line, t.id.as_str(), t.text.as_str(), t.done))
            .collect();
        assert_eq!(got, [(2, "T5", "a", false), (3, "T4", "b", true)]);
        assert_eq!(tasks[1].bd.as_deref(), Some("x-1"));
        assert_eq!(
            render_tasks(body, &tasks),
            "- [ ] outside\n## Tasks\n- [ ] T5: a\n - [x] T4: b [bd:x-1]\n- [ ]\n## Next\n- [ ] no"
        );
        assert_eq!(parse_tasks("- [ ] a").len(), 1);
    }

    #[test]
    fn what_blocks_approval() {
        let ready = "## Requirements\n\n- R1: x\n  - Accept: y\n\n## Tasks\n- [ ] a\n";
        assert!(lint(ready).is_empty());
        assert_eq!(
            lint(&ready.replace("Accept: y", "Accept:")),
            ["no requirement has an 'Accept:' criterion"]
        );
        assert_eq!(
            lint("## Requirements\n- R1:\n## Other\nR2: elsewhere\n"),
            [
                "Requirements has no filled-in 'R<n>: ...' item",
                "Tasks has no checkbox items"
            ]
        );
    }
}
