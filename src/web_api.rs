//! What `kb web` answers under /api. Reading only, so far.
use std::collections::BTreeSet;
use std::path::Path;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::web::{self, error, Reply, Request};
use crate::{editor, folders, inbox, index, modify, repo, search, todos};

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
    let rows = match search::search(root, &query) {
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
