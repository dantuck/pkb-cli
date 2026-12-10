//! What `kb web` answers under /api, but for the Manage panel (see manage.rs).
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::web::{self, error, Reply, Request};
use crate::{
    config, editor, folders, git, inbox, index, journal, modify, new, repo, search, todos,
};

const SNIPPET: usize = 600;

/// A card's preview: the body without its leading heading, cut on a line or word boundary.
fn snippet(body: &str) -> String {
    let body = body.trim_start_matches('\n');
    let heading = Regex::new(r"^#{1,6}\s+\S.*(?:\n+|$)").expect("a valid pattern");
    let text = heading.replace(body, "");
    let text = text.trim_start_matches('\n');
    let Some((end, _)) = text.char_indices().nth(SNIPPET) else {
        return text.trim_end().to_string();
    };
    let cut = &text[..end];
    let cut = match cut.contains('\n') {
        true => cut.rsplit_once('\n'),
        false => cut.rsplit_once(' '),
    }
    .map_or(cut, |(kept, _)| kept);
    format!("{}…", cut.trim_end())
}

/// A page without its file and body.
fn about(page: &folders::Page) -> Value {
    json!({"id": page.id, "project": page.project, "path": page.path, "area": page.area, "type": page.kind,
           "title": page.title})
}

fn flag(request: &Request, name: &str) -> bool {
    request
        .query
        .get(name)
        .is_some_and(|value| value == "1" || value == "true")
}

fn find(root: &Path, request: &Request) -> Reply {
    let text = request.query.get("q").map_or("", |q| q.trim());
    if text.is_empty() {
        return error(400, "missing ?q=");
    }
    let get = |name: &str| request.query.get(name).map(String::as_str);
    let query = search::Query {
        text,
        kind: get("type"),
        tag: get("tag"),
        all: flag(request, "all"),
        mode: search::Mode::Auto,
    };
    let only = get("project");
    // pages from added folders have no tags
    let pages: Vec<Value> = match query.tag {
        Some(_) => Vec::new(),
        None => folders::search(text, only, query.kind)
            .into_iter()
            .map(|page| {
                json!({"id": page.id, "title": page.title, "type": page.kind.unwrap_or("doc"), "path": page.path,
                       "project": page.project, "excerpt": search::excerpt(&page.body, text)})
            })
            .collect(),
    };
    if only.is_some() {
        return Reply::Json(200, json!({"items": pages}));
    }
    let rows = match search::search(root, &query, &mut Vec::new()) {
        Ok(rows) => rows,
        Err(why) => {
            let status = if why.contains("corrupt") { 503 } else { 400 };
            return error(status, why.trim_start_matches("search error: "));
        }
    };
    if rows.is_none() && pages.is_empty() {
        return error(503, "no search index found -- run `kb index` first");
    }
    let rows = rows.unwrap_or_default();
    let bodies = match search::bodies(root, &rows) {
        Ok(bodies) => bodies,
        Err(_) if rows.is_empty() => Default::default(),
        Err(why) => return error(500, why),
    };
    let notes: Vec<Value> = rows
        .iter()
        .map(|row| {
            let body = bodies.get(&row.id).map_or("", String::as_str);
            json!({"id": row.id, "title": row.title, "type": row.kind, "path": row.path,
                   "snippet": snippet(body), "excerpt": search::excerpt(body, text)})
        })
        .collect();
    Reply::Json(200, json!({"items": folders::interleave(notes, pages)}))
}

/// Everything in the index, newest first, but for the noise of synced TODOs.
fn feed(root: &Path, request: &Request) -> Result<Reply, String> {
    if !index::file(root).exists() {
        return Ok(error(503, "no search index found -- run `kb index` first"));
    }
    let limit = match request.query.get("limit") {
        Some(text) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid limit '{text}'"))?,
        None => 20,
    }
    .min(100);
    let mut wheres = vec!["IFNULL(f.source, '') != 'beads'".to_string()];
    let mut values = Vec::new();
    let mut only = |clause: &str, value: Option<String>| {
        if let Some(value) = value {
            wheres.push(clause.to_string());
            values.push(value);
        }
    };
    only("f.created < ?", request.query.get("before").cloned());
    only(
        "(' ' || f.tags || ' ') LIKE ?",
        request.query.get("tag").map(|tag| format!("% {tag} %")),
    );
    only("f.type = ?", request.query.get("type").cloned());
    let sql = format!(
        "SELECT f.id, f.title, f.type, f.path, f.created, f.updated, f.tags, fts.body FROM files f \
         JOIN fts ON fts.id = f.id WHERE {} ORDER BY f.created DESC LIMIT {limit}",
        wheres.join(" AND ")
    );
    let sql_error = |why: rusqlite::Error| why.to_string();
    let db = index::open(root).map_err(sql_error)?;
    let mut statement = db.prepare(&sql).map_err(sql_error)?;
    let items: Vec<Value> = statement
        .query_map(rusqlite::params_from_iter(values), |row| {
            let text = |at| row.get::<_, Option<String>>(at);
            let tags = text(6)?.unwrap_or_default();
            Ok(json!({"id": text(0)?, "title": text(1)?, "type": text(2)?, "path": text(3)?, "created": text(4)?,
                      "updated": text(5)?, "tags": tags.split(' ').filter(|t| !t.is_empty()).collect::<Vec<_>>(),
                      "snippet": snippet(&text(7)?.unwrap_or_default())}))
        })
        .and_then(Iterator::collect)
        .map_err(sql_error)?;
    let next = match items.last() {
        Some(last) if items.len() as i64 == limit => last["created"].clone(),
        _ => Value::Null,
    };
    Ok(Reply::Json(200, json!({"items": items, "next": next})))
}

/// Where to edit a read-only mirror instead: synced files are made read-only, and each ends
/// with a link to where it lives.
fn read_only(path: &Path, body: &str) -> Value {
    if !path
        .metadata()
        .is_ok_and(|meta| meta.permissions().readonly())
    {
        return Value::Null;
    }
    let link = Regex::new(r"\[([^\]]+)\]\((https?://\S+)\)\s*$").expect("a valid pattern");
    match link.captures(body.trim()) {
        Some(found) => json!({"label": &found[1], "url": &found[2]}),
        None => json!({"label": "its source", "url": null}),
    }
}

fn entry(root: &Path, id: &str) -> Reply {
    match repo::find(root, id) {
        Some(entry) => {
            let readonly = read_only(&root.join(&entry.path), &entry.body);
            let fields = Value::Object(entry.fields);
            Reply::Json(
                200,
                json!({"id": id, "path": entry.path, "frontmatter": fields, "body": entry.body,
                                    "readonly": readonly}),
            )
        }
        None => error(404, format!("no entry with id '{id}'")),
    }
}

fn links(root: &Path, id: &str) -> Reply {
    let (mut found, mut backlinks) = (None, Vec::new());
    for entry in repo::entries(root) {
        let links = modify::list(&entry.fields, "links");
        let field = |name: &str| entry.fields.get(name).cloned().unwrap_or(Value::Null);
        if links.iter().any(|link| link == id) {
            backlinks.push(json!({"id": field("id"), "title": field("title"), "path": entry.path}));
        }
        if field("id") == id {
            found = Some((links, entry.path));
        }
    }
    match found {
        Some((forward, path)) => Reply::Json(
            200,
            json!({"id": id, "path": path, "forward": forward, "backlinks": backlinks}),
        ),
        None => error(404, format!("no entry with id '{id}'")),
    }
}

fn entries(root: &Path, exclude: Option<&String>) -> Reply {
    let text = |fields: &Map<String, Value>, name| {
        fields
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let mut found: Vec<(String, Value)> = repo::entries(root)
        .filter_map(|entry| {
            let id = text(&entry.fields, "id");
            let item = json!({"id": id, "title": text(&entry.fields, "title"), "type": text(&entry.fields, "type")});
            (!id.is_empty()).then_some((id, item))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let items: Vec<Value> = found
        .into_iter()
        .filter(|(id, _)| exclude != Some(id))
        .map(|(_, item)| item)
        .collect();
    Reply::Json(200, json!({"items": items}))
}

fn waiting(root: &Path) -> Reply {
    let items: Vec<Value> = inbox::items(root)
        .into_iter()
        .map(|i| json!({"id": i.id, "name": i.name, "title": i.title, "age_days": i.age_days, "created": i.created}))
        .collect();
    Reply::Json(200, json!({"items": items}))
}

fn without_bd() -> Option<Reply> {
    (!editor::which("bd")).then(|| error(503, "bd CLI not found"))
}

fn todo_list(root: &Path, all: bool) -> Reply {
    without_bd().unwrap_or_else(|| match todos::list(root, all) {
        Ok(issues) => Reply::Json(200, json!({"items": issues})),
        Err(why) => error(502, why),
    })
}

/// What a TODO is blocked by, and what it blocks.
fn dependencies(root: &Path, id: &str) -> Reply {
    let direction = |direction: &str| -> Result<Value, String> {
        let out = todos::bd(
            root,
            &["dep", "list", id, "--direction", direction, "--json"],
        )?;
        match out.is_empty() {
            true => Ok(json!([])),
            false => serde_json::from_str(&out).map_err(|why| why.to_string()),
        }
    };
    without_bd().unwrap_or_else(|| {
        match direction("down").and_then(|down| Ok((down, direction("up")?))) {
            Ok((blocked_by, blocks)) => {
                Reply::Json(200, json!({"blocked_by": blocked_by, "blocks": blocks}))
            }
            Err(why) => error(502, why),
        }
    })
}

fn added_folders() -> Reply {
    let items: Vec<Value> = folders::summaries()
        .into_iter()
        .map(|(f, pages, missing)| json!({"name": f.name, "path": f.path, "pages": pages, "missing": missing}))
        .collect();
    Reply::Json(200, json!({"items": items, "ignored": folders::ignored()}))
}

fn folder(name: &str) -> Reply {
    match folders::pages(name) {
        Ok((folder, pages)) => {
            let pages: Vec<Value> = pages.iter().map(about).collect();
            Reply::Json(
                200,
                json!({"name": folder.name, "path": folder.path, "pages": pages}),
            )
        }
        Err(why) => error(404, why),
    }
}

fn folder_page(name: &str, path: &str) -> Reply {
    match folders::get_page(name, path) {
        Ok(page) => {
            let mut value = about(&page);
            value["file"] = page.file.into();
            value["body"] = page.body.into();
            Reply::Json(200, value)
        }
        Err(why) => error(404, why),
    }
}

/// An image or video a page refers to, from inside its folder.
fn folder_file(name: &str, path: &str) -> Reply {
    // an SVG opened by itself could run script as this page: sandbox whatever is served
    const SANDBOX: &[(&str, &str)] = &[
        (
            "Content-Security-Policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        ),
        ("X-Content-Type-Options", "nosniff"),
    ];
    match folders::media(name, path) {
        Some((base, file)) => web::file_under(&base, &file.to_string_lossy(), SANDBOX),
        None => error(404, "not found"),
    }
}

/// None if this is not a route that reads.
pub fn get(root: &Path, request: &Request) -> Option<Reply> {
    let parts: Vec<&str> = request.path.strip_prefix("/api/")?.split('/').collect();
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let value = |name: &str| request.query.get(name).map_or("", String::as_str);
    Some(match parts.as_slice() {
        ["health"] => Reply::Json(200, json!({"ok": true, "root": root.to_string_lossy()})),
        ["search"] => find(root, request),
        ["feed"] => feed(root, request).unwrap_or_else(|why| error(500, why)),
        ["tags"] => {
            let tags: BTreeSet<String> = repo::entries(root)
                .flat_map(|entry| modify::list(&entry.fields, "tags"))
                .collect();
            Reply::Json(200, json!({"tags": tags}))
        }
        ["entries"] => entries(root, request.query.get("exclude")),
        ["entries", id] => entry(root, id),
        ["entries", id, "links"] => links(root, id),
        ["inbox"] => waiting(root),
        ["todo"] => todo_list(root, flag(request, "all")),
        ["todo", id, "deps"] => dependencies(root, id),
        ["folders"] => added_folders(),
        ["folders", name] => folder(&web::decode(name)),
        ["folders", name, "page"] => folder_page(&web::decode(name), value("path")),
        ["folders", name, "file"] => folder_file(&web::decode(name), value("path")),
        ["events"] => match index::file(root) {
            db if db.exists() => Reply::Events(db),
            _ => error(503, "no search index found -- run `kb index` first"),
        },
        _ => return None,
    })
}

// --------------------------------------------------------------------------- changes

/// A string the page sent, or "".
fn sent<'a>(request: &'a Request, name: &str) -> &'a str {
    request.body[name].as_str().unwrap_or_default()
}

fn sent_list<'a>(request: &'a Request, name: &str) -> Vec<&'a str> {
    request.body[name]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn ok(value: Value) -> Reply {
    Reply::Json(200, value)
}

fn created(value: Value) -> Reply {
    Reply::Json(201, value)
}

fn capture(root: &Path, request: &Request) -> Reply {
    let text = sent(request, "text").trim();
    match journal::append(root, chrono::Local::now().date_naive(), text) {
        Ok(Some((path, time))) => created(json!({"path": path, "time": time})),
        Ok(None) => error(400, "empty"),
        Err(why) => error(500, why),
    }
}

fn core_types() -> String {
    let names: Vec<String> = new::CORE_TYPES
        .iter()
        .map(|kind| format!("'{kind}'"))
        .collect();
    format!("type must be one of [{}]", names.join(", "))
}

fn create_entry(root: &Path, request: &Request) -> Reply {
    let title = sent(request, "title").trim();
    if title.is_empty() {
        return error(400, "title is required");
    }
    let kind = sent(request, "type");
    if !new::CORE_TYPES.contains(&kind) {
        return error(400, core_types());
    }
    let entry = new::NewEntry {
        kind,
        title,
        tags: sent_list(request, "tags"),
        links: sent_list(request, "links"),
        body: request.body["body"].as_str(),
    };
    match new::create(root, &entry) {
        Ok((id, path)) => created(json!({"id": id, "path": path})),
        Err(why) => error(400, why),
    }
}

/// Why an entry can't be changed: it isn't there, or it mirrors something synced.
fn unchangeable(root: &Path, id: &str) -> Option<Reply> {
    let Some(entry) = repo::find(root, id) else {
        return Some(error(404, format!("no entry with id '{id}'")));
    };
    let source = read_only(&root.join(&entry.path), &entry.body);
    let (label, url) = (source["label"].as_str()?, source["url"].as_str());
    let from = url.map_or_else(|| label.to_string(), |url| format!("{label} ({url})"));
    Some(Reply::Json(
        409,
        json!({"error": format!("read-only: synced from {from} -- edit it there instead"), "readonly": true,
               "source_label": label, "source_url": url}),
    ))
}

/// Add to or remove from an entry's tags or links.
fn change_list(root: &Path, request: &Request, id: &str, key: &str) -> Reply {
    unchangeable(root, id).unwrap_or_else(|| {
        let (add, remove) = (sent_list(request, "add"), sent_list(request, "rm"));
        match modify::set_list(root, id, key, &add, &remove) {
            Ok((_, after)) => ok(json!({ key: after })),
            Err(why) => error(400, why),
        }
    })
}

fn change_content(root: &Path, request: &Request, id: &str) -> Reply {
    unchangeable(root, id).unwrap_or_else(|| {
        let (title, body) = (
            request.body["title"].as_str(),
            request.body["body"].as_str(),
        );
        match modify::edit(root, id, title, body, None) {
            Ok((title, body)) => ok(json!({"title": title, "body": body})),
            Err(why) => error(400, why),
        }
    })
}

/// Do something with the inbox item `id`.
fn with_item(
    root: &Path,
    id: &str,
    act: impl FnOnce(inbox::Found) -> Result<(Value, String), String>,
) -> Reply {
    let Some(item) = inbox::find(root, id) else {
        return error(404, format!("no inbox item with id '{id}'"));
    };
    match act(item) {
        Ok((_, message)) => ok(json!({"message": message})),
        Err(why) => error(500, why),
    }
}

fn promote(root: &Path, request: &Request, id: &str) -> Reply {
    let kind = sent(request, "type");
    if !new::CORE_TYPES.contains(&kind) {
        return error(400, core_types());
    }
    with_item(root, id, |item| inbox::promote(root, item, kind))
}

/// bd's answer as a reply.
fn said(done: Result<String, String>) -> Reply {
    match done {
        Ok(message) => ok(json!({"message": message})),
        Err(why) => error(502, why),
    }
}

fn create_todo(root: &Path, request: &Request) -> Reply {
    let title = sent(request, "title").trim();
    if title.is_empty() {
        return error(400, "missing title");
    }
    let priority = match &request.body["priority"] {
        Value::Null => "2".to_string(),
        other => other
            .as_str()
            .map_or_else(|| other.to_string(), str::to_string),
    };
    let todo = todos::NewTodo {
        title,
        description: request.body["description"].as_str(),
        priority: &priority,
        kind: request.body["type"].as_str().unwrap_or("task"),
        labels: request.body["labels"].as_str(),
        due: Some(sent(request, "due").trim()),
        json: false,
    };
    match todos::create(root, &todo) {
        Ok(message) => created(json!({"message": message})),
        Err(why) => error(502, why),
    }
}

fn update_todo(root: &Path, request: &Request, id: &str) -> Reply {
    let given = |name: &str| match &request.body[name] {
        Value::Null => None,
        other => Some(
            other
                .as_str()
                .map_or_else(|| other.to_string(), str::to_string),
        ),
    };
    let mut changes: Vec<(&str, String)> = Vec::new();
    for (name, flag) in [
        ("priority", "--priority"),
        ("type", "--type"),
        ("description", "--description"),
        ("assignee", "--assignee"),
    ] {
        changes.extend(given(name).map(|value| (flag, value)));
    }
    for (name, flag) in [
        ("add_label", "--add-label"),
        ("remove_label", "--remove-label"),
    ] {
        changes.extend(
            given(name)
                .filter(|value| !value.is_empty())
                .map(|value| (flag, value)),
        );
    }
    // "" clears the date; changing it re-arms the reminder
    if let Some(due) = given("due") {
        let when = if due.is_empty() {
            due
        } else {
            todos::resolve_when(&due, todos::now())
        };
        todos::forget(id);
        changes.push(("--due", when));
    }
    if changes.is_empty() {
        return error(400, "nothing to update");
    }
    let mut args = vec!["update", id];
    args.extend(
        changes
            .iter()
            .flat_map(|(flag, value)| [*flag, value.as_str()]),
    );
    said(todos::bd(root, &args))
}

fn delete_todo(root: &Path, request: &Request, id: &str) -> Reply {
    // echoed back, so that a stray request can't destroy anything
    if sent(request, "confirm") != id {
        return error(400, "confirmation required");
    }
    said(todos::bd(root, &["delete", id, "--force"]))
}

/// (the one that depends, the one it depends on)
fn ends<'a>(id: &'a str, other: &'a str, direction: &str) -> Option<(&'a str, &'a str)> {
    match direction {
        "blocked_by" => Some((id, other)),
        "blocks" => Some((other, id)),
        _ => None,
    }
}

fn add_dependency(root: &Path, request: &Request, id: &str) -> Reply {
    let target = sent(request, "target_id").trim();
    match ends(id, target, sent(request, "direction")).filter(|_| !target.is_empty()) {
        Some((from, to)) => match todos::bd(root, &["dep", "add", from, to]) {
            Ok(message) => created(json!({"message": message})),
            Err(why) => error(502, why),
        },
        None => error(
            400,
            "need target_id and direction ('blocked_by' or 'blocks')",
        ),
    }
}

fn remove_dependency(root: &Path, request: &Request, id: &str, target: &str) -> Reply {
    let direction = request.query.get("direction").map_or("", String::as_str);
    match ends(id, target, direction) {
        Some((from, to)) => said(todos::bd(root, &["dep", "remove", from, to])),
        None => error(400, "need ?direction=blocked_by or ?direction=blocks"),
    }
}

fn todo_action(root: &Path, request: &Request, id: &str, action: &str) -> Reply {
    let done = |args: &[&str]| said(todos::bd(root, args));
    match action {
        "show" | "close" | "reopen" => done(&[action, id]),
        "unsnooze" => done(&["undefer", id]),
        "comment" => match sent(request, "text").trim() {
            "" => error(400, "missing text"),
            text => done(&["comment", id, text]),
        },
        "snooze" => match sent(request, "until").trim() {
            "" => error(400, "missing until"),
            until => said(todos::snooze(root, id, until).map(|()| format!("ok {id}"))),
        },
        _ => error(404, format!("unknown action '{action}'")),
    }
}

// --------------------------------------------------------------------------- folder list

/// The full path the page gave: a relative one would mean wherever the server happens to run.
fn full_path(request: &Request, key: &str) -> Result<String, Reply> {
    let given = sent(request, key).trim();
    let path = match given.strip_prefix("~/") {
        Some(rest) => config::home().join(rest),
        None if given == "~" => config::home(),
        None => PathBuf::from(given),
    };
    match path.is_absolute() {
        true => Ok(path.to_string_lossy().into_owned()),
        false => Err(error(400, "give a full path, or one starting with ~/")),
    }
}

fn refused(why: String) -> Reply {
    error(400, why)
}

fn add_folder(request: &Request) -> Reply {
    let path = match full_path(request, "path") {
        Ok(path) => path,
        Err(reply) => return reply,
    };
    let name = Some(sent(request, "name").trim()).filter(|name| !name.is_empty());
    match folders::add(&path, name) {
        Ok((folder, pages)) => {
            ok(json!({"name": folder.name, "path": folder.path, "pages": pages}))
        }
        Err(folders::AddError::NameTaken(name)) => Reply::Json(
            400,
            json!({"error": format!("a folder named '{name}' already exists: pick another with --name"),
                   "name_taken": name}),
        ),
        Err(why) => refused(why.message()),
    }
}

/// Lists only. A POST so that other sites can't have this machine searched.
fn scan_folders(request: &Request) -> Reply {
    let directory = match full_path(request, "directory") {
        Ok(directory) => directory,
        Err(reply) => return reply,
    };
    match folders::scan(&directory, folders::SCAN_DEPTH) {
        Ok(scan) => {
            let found: Vec<Value> = scan
                .found
                .iter()
                .map(|p| json!({"name": p.name, "path": p.path, "pages": p.pages, "types": p.types, "added": p.added}))
                .collect();
            ok(json!({"directory": scan.directory, "found": found, "ignored": scan.ignored}))
        }
        Err(why) => refused(why),
    }
}

fn ignore_folder(request: &Request) -> Reply {
    full_path(request, "path").map_or_else(
        |reply| reply,
        |path| match folders::ignore(&path) {
            Ok((path, removed)) => ok(json!({"ignored": path, "removed": removed})),
            Err(why) => refused(why),
        },
    )
}

fn unignore_folder(request: &Request) -> Reply {
    full_path(request, "path").map_or_else(
        |reply| reply,
        |path| match folders::unignore(&path) {
            Ok(path) => ok(json!({"unignored": path})),
            Err(why) => refused(why),
        },
    )
}

fn open_page(request: &Request, name: &str) -> Reply {
    match folders::open_page(name, sent(request, "path")) {
        Ok((file, with)) => ok(json!({"opened": file, "with": with})),
        Err(why) => error(404, why),
    }
}

/// What the data repo has waiting is sent to its upstream.
fn push(root: &Path) -> Reply {
    match git::push(root) {
        Ok(()) => {
            let upstream = git::upstream(root).map(|u| u.name).unwrap_or_default();
            ok(json!({"ok": true, "message": upstream}))
        }
        Err(why) => ok(json!({"ok": false, "message": why})),
    }
}

/// None if this is not a route that changes something.
pub fn change(root: &Path, request: &Request) -> Option<Reply> {
    let parts: Vec<&str> = request.path.strip_prefix("/api/")?.split('/').collect();
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let with_bd = |reply: &dyn Fn() -> Reply| without_bd().unwrap_or_else(reply);
    Some(match (request.method.as_str(), parts.as_slice()) {
        ("POST", ["capture"]) => capture(root, request),
        ("POST", ["entries"]) => create_entry(root, request),
        ("PATCH", ["entries", id, "tags"]) => change_list(root, request, id, "tags"),
        ("PATCH", ["entries", id, "links"]) => change_list(root, request, id, "links"),
        ("PATCH", ["entries", id]) => change_content(root, request, id),
        ("POST", ["inbox", id, "promote"]) => promote(root, request, id),
        ("POST", ["inbox", id, "redirect"]) => {
            with_item(root, id, |item| inbox::redirect(root, item))
        }
        ("DELETE", ["inbox", id]) => with_item(root, id, |item| inbox::discard(root, item)),
        ("POST", ["todo"]) => with_bd(&|| create_todo(root, request)),
        ("PATCH", ["todo", id]) => with_bd(&|| update_todo(root, request, id)),
        ("DELETE", ["todo", id]) => with_bd(&|| delete_todo(root, request, id)),
        ("POST", ["todo", id, "deps"]) => with_bd(&|| add_dependency(root, request, id)),
        ("DELETE", ["todo", id, "deps", target]) => {
            with_bd(&|| remove_dependency(root, request, id, target))
        }
        ("POST", ["todo", id, action]) => match *action {
            "show" | "close" | "comment" | "reopen" | "snooze" | "unsnooze" => {
                with_bd(&|| todo_action(root, request, id, action))
            }
            _ => todo_action(root, request, id, action),
        },
        ("POST", ["folders"]) => add_folder(request),
        ("POST", ["folders", "scan"]) => scan_folders(request),
        ("POST", ["folders", "ignore"]) => ignore_folder(request),
        ("POST", ["folders", "unignore"]) => unignore_folder(request),
        ("DELETE", ["folders", name]) => {
            let name = web::decode(name);
            match folders::remove(&name) {
                Ok(()) => ok(json!({"removed": name})),
                Err(why) => refused(why),
            }
        }
        ("POST", ["folders", name, "open"]) => open_page(request, &web::decode(name)),
        ("POST", ["push"]) => push(root),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_a_body() {
        assert_eq!(snippet("\n# Title\n\ntext\n\n"), "text");
        assert_eq!(snippet("#hashtag\n"), "#hashtag");
        let lines = format!("{}\n{}", "a".repeat(500), "b".repeat(500));
        assert_eq!(snippet(&lines), format!("{}…", "a".repeat(500)));
        assert_eq!(snippet(&"é".repeat(700)).chars().count(), 601);
    }
}
