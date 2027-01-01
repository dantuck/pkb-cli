//! `kb inbox`: what is waiting to be filed, and filing it.
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{json, Map, Value};

use crate::new::{folder, slugify, CORE_TYPES};
use crate::{attach, index, journal, modify, repo};

pub struct Item {
    pub name: String,
    pub id: Option<Value>,
    pub title: String,
    pub created: Option<String>,
    pub age_days: Option<i64>,
}

/// When `created` says, or None if it is not a timestamp. One with no time zone, which `kb validate`
/// accepts, is taken to be UTC.
pub fn created_at(created: &str) -> Option<DateTime<Utc>> {
    if let Ok(time) = DateTime::parse_from_rfc3339(created) {
        return Some(time.with_timezone(&Utc));
    }
    let naive = created.parse::<chrono::NaiveDateTime>().ok()?;
    Some(naive.and_utc())
}

/// Whole days since `created`, or None if it is not a timestamp.
fn age_days(created: &str, now: DateTime<Utc>) -> Option<i64> {
    let then = created_at(created)?;
    Some(
        now.signed_duration_since(then)
            .num_seconds()
            .div_euclid(86_400),
    )
}

/// The date an item was created, in its own time zone.
fn created_date(created: &str) -> Option<NaiveDate> {
    journal::parse_date(created.get(..10)?)
}

fn files(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join("inbox")) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    files.sort();
    files
}

fn title(fields: &Map<String, Value>, name: &str) -> String {
    let title = fields
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if title.is_empty() { name } else { title }.to_string()
}

/// What is in inbox/, by file name.
pub fn items(root: &Path) -> Vec<Item> {
    let now = Utc::now();
    files(root)
        .into_iter()
        .map(|name| {
            let fields = modify::read(&root.join("inbox").join(&name))
                .map(|(fields, _)| fields)
                .ok();
            let fields = fields.unwrap_or_default();
            let created = fields
                .get("created")
                .and_then(Value::as_str)
                .map(String::from);
            Item {
                id: fields.get("id").cloned(),
                title: title(&fields, &name),
                age_days: created
                    .as_deref()
                    .and_then(|created| age_days(created, now)),
                created,
                name,
            }
        })
        .collect()
}

pub struct Found {
    name: String,
    path: PathBuf,
    fields: Map<String, Value>,
    body: String,
}

/// The item in the file `name`, if it can be read.
pub fn open(root: &Path, name: &str) -> Option<Found> {
    let path = root.join("inbox").join(name);
    let (fields, body) = modify::read(&path).ok()?;
    Some(Found {
        name: name.to_string(),
        path,
        fields,
        body,
    })
}

pub fn find(root: &Path, id: &str) -> Option<Found> {
    let has_id = |item: &Found| item.fields.get("id").and_then(Value::as_str) == Some(id);
    files(root)
        .into_iter()
        .filter_map(|name| open(root, &name))
        .find(has_id)
}

fn remove(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

/// What was done, as `--json` reports it and as text.
type Done = Result<(Value, String), String>;

/// Move an item into the folder of `kind`. Returns (id, title, new path).
fn file_as(root: &Path, mut item: Found, kind: &str) -> Result<(String, String, String), String> {
    let title = title(&item.fields, &item.name);
    let id = item
        .fields
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let extension = (!CORE_TYPES.contains(&kind)).then_some(kind);
    item.fields.insert("type".into(), kind.into());
    item.fields.insert("extension".into(), json!(extension));
    modify::touch(&mut item.fields);
    let path = format!("{}/{id}-{}.md", folder(kind), slugify(&title));
    std::fs::create_dir_all(root.join(folder(kind))).map_err(|error| error.to_string())?;
    modify::write(&root.join(&path), &item.fields, &item.body)?;
    remove(&item.path)?;
    Ok((id, title, path))
}

/// File an item as core content of type `kind`.
pub fn promote(root: &Path, item: Found, kind: &str) -> Done {
    let (id, title, path) = file_as(root, item, kind)?;
    index::saved(root, &format!("inbox promote: {title} -> {kind}"));
    let value = json!({"action": "promote", "id": id, "type": kind, "path": path});
    Ok((value, format!("promoted -> {path}")))
}

/// Keep an item as a note with no Diataxis type.
pub fn keep(root: &Path, item: Found) -> Done {
    let (id, title, path) = file_as(root, item, "note")?;
    index::saved(root, &format!("inbox keep: {title}"));
    let value = json!({"action": "keep", "id": id, "type": "note", "path": path});
    Ok((value, format!("kept -> {path}")))
}

/// `body` less a first line that only repeats the title, as `kb new` writes.
fn without_heading<'a>(body: &'a str, title: &str) -> &'a str {
    let body = body.trim();
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    match first.trim_end().strip_prefix("# ") {
        Some(heading) if heading == title => rest.trim(),
        _ => body,
    }
}

/// Append an item to the journal entry of the day it was created, and drop it.
pub fn redirect(root: &Path, item: Found) -> Done {
    let title = title(&item.fields, &item.name);
    let day = item
        .fields
        .get("created")
        .and_then(Value::as_str)
        .and_then(created_date)
        .unwrap_or_else(|| chrono::Local::now().date_naive());
    let file = journal::ensure(root, day)?;
    let existing = repo::read_text(&file).map_err(|error| error.to_string())?;
    let text = format!(
        "{}\n\n## {title}\n\n{}\n",
        existing.trim_end_matches('\n'),
        without_heading(&item.body, &title)
    );
    std::fs::write(&file, text).map_err(|error| error.to_string())?;
    remove(&item.path)?;
    index::saved(root, &format!("inbox redirect: {title}"));
    let path = journal::path(day);
    let value = json!({"action": "redirect", "id": item.fields.get("id"), "path": path});
    Ok((value, format!("redirected -> {path}")))
}

pub fn discard(root: &Path, item: Found) -> Done {
    remove(&item.path)?;
    if let Some(id) = item.fields.get("id").and_then(Value::as_str) {
        attach::remove_unlinked(root, id)?;
    }
    index::saved(root, &format!("inbox discard: {}", item.name));
    let value = json!({"action": "discard", "name": item.name});
    Ok((value, format!("discarded {}", item.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_in_whole_days_rounding_down() {
        let now = "2026-01-10T00:00:00Z".parse().unwrap();
        assert_eq!(age_days("2026-01-08T12:00:00.5+00:00", now), Some(1));
        assert_eq!(age_days("2026-01-10T12:00:00Z", now), Some(-1));
        // no time zone: UTC (kb-ysy, where Python crashed)
        assert_eq!(age_days("2026-01-08T12:00:00", now), Some(1));
        assert_eq!(age_days("2026-01-08T12:00:00.25", now), Some(1));
        assert_eq!(age_days("soon", now), None);
    }

    #[test]
    fn takes_the_date_as_written() {
        let expected = NaiveDate::from_ymd_opt(2026, 1, 8);
        assert_eq!(created_date("2026-01-08T23:00:00-07:00"), expected);
        assert_eq!(created_date("2026-01-08"), expected);
        assert_eq!(created_date("soon"), None);
    }
}
