//! Rewriting an existing entry: tags, links and the body.
use std::path::Path;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::{frontmatter, git, repo};

/// An entry's list field; like Python, a bare string reads one character at a time.
pub fn list(fields: &Map<String, Value>, key: &str) -> Vec<String> {
    match fields.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        Some(Value::String(text)) => text.chars().map(String::from).collect(),
        _ => Vec::new(),
    }
}

/// The list after adding and removing, as Python does it.
fn apply(current: &[String], add: &[&str], remove: &[&str]) -> Vec<String> {
    let mut items = current.to_vec();
    items.extend(
        add.iter()
            .filter(|item| !current.iter().any(|had| had == *item))
            .map(|item| item.to_string()),
    );
    items.retain(|item| !remove.contains(&item.as_str()));
    items
}

/// Where a read-only mirror says to edit instead: the markdown link that ends its body.
fn source_link(body: &str) -> Option<(&str, &str)> {
    let (before, url) = body.trim().strip_suffix(')')?.rsplit_once("](")?;
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    if rest.is_empty() || url.contains(char::is_whitespace) {
        return None;
    }
    let open = before.rfind(']').map_or(0, |at| at + 1);
    let label = before[open..].split_once('[')?.1;
    (!label.is_empty()).then_some((label, url))
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn missing(id: &str) -> String {
    format!("no entry with id '{id}'")
}

/// Synced mirrors are left read-only on disk; changing one would be undone by the next sync.
fn refuse_mirror(path: &Path, body: &str) -> Result<(), String> {
    if !path
        .metadata()
        .is_ok_and(|meta| meta.permissions().readonly())
    {
        return Ok(());
    }
    let from = match source_link(body) {
        Some((label, url)) => format!("{label} ({url})"),
        None => "its source".into(),
    };
    Err(format!(
        "read-only: synced from {from} -- edit it there instead"
    ))
}

/// Lock the entry, let `change` alter it, and if it did, write it with a new `updated` and commit.
fn rewrite<T>(
    root: &Path,
    id: &str,
    message: &str,
    change: impl FnOnce(&mut Map<String, Value>, &mut String) -> Result<(bool, T), String>,
) -> Result<T, String> {
    let found = repo::find(root, id).ok_or_else(|| missing(id))?;
    let path = root.join(&found.path);
    refuse_mirror(&path, &found.body)?;
    let io = |error: std::io::Error| error.to_string();
    let mut lock_path = path.clone().into_os_string();
    lock_path.push(".lock");
    let _lock = repo::lock(Path::new(&lock_path)).map_err(io)?;
    let text = repo::read_text(&path).map_err(io)?;
    let (mut fields, mut body) = frontmatter::parse(&text)?;
    let (changed, result) = change(&mut fields, &mut body)?;
    if changed {
        let now = chrono::Local::now()
            .format("%Y-%m-%dT%H:%M:%S%.6f%:z")
            .to_string();
        fields.insert("updated".into(), now.into());
        let text = frontmatter::dump(&fields) + "\n" + body.trim_start_matches('\n');
        std::fs::write(&path, text).map_err(io)?;
        git::autocommit(root, message);
    }
    Ok(result)
}

/// Add to or remove from `tags` or `links`. Returns the list before and after.
pub fn set_list(
    root: &Path,
    id: &str,
    key: &str,
    add: &[&str],
    remove: &[&str],
) -> Result<(Vec<String>, Vec<String>), String> {
    rewrite(root, id, &format!("{key}: {id}"), |fields, _| {
        if key == "links" && !add.is_empty() {
            let ids = repo::ids(root);
            let unknown: Vec<&str> = add
                .iter()
                .copied()
                .filter(|target| !ids.contains(*target))
                .collect();
            if !unknown.is_empty() {
                return Err(format!(
                    "unknown id(s), not found in this repo: {}",
                    unknown.join(", ")
                ));
            }
        }
        let before = list(fields, key);
        let after = apply(&before, add, remove);
        let changed = before != after;
        if changed {
            fields.insert(key.into(), after.clone().into());
        }
        Ok((changed, (before, after)))
    })
}

/// Replace the body, only if its SHA-256 is still `expect`. Returns the title and body.
pub fn edit(
    root: &Path,
    id: &str,
    new_body: &str,
    expect: Option<&str>,
) -> Result<(Value, String), String> {
    rewrite(root, id, &format!("edit: {id}"), |fields, body| {
        if expect.is_some_and(|hash| !hash.is_empty() && hash != sha256_hex(body)) {
            return Err("the entry changed since it was opened -- reopen it and edit again".into());
        }
        let changed = body != new_body;
        if changed {
            *body = new_body.to_string();
        }
        let title = fields.get("title").cloned().unwrap_or(Value::Null);
        Ok((changed, (title, body.clone())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_what_is_new_and_removes_every_match() {
        let tags: Vec<String> = ["a", "b", "a"].map(String::from).into();
        assert_eq!(apply(&tags, &["b", "c"], &[]), ["a", "b", "a", "c"]);
        assert_eq!(apply(&tags, &[], &["a", "x"]), ["b"]);
        assert_eq!(apply(&tags, &[], &["x"]), tags);
    }

    #[test]
    fn finds_the_link_that_ends_a_mirror() {
        let body = "see [this](https://a.invalid) first\n\n[GitHub issue](https://b.invalid/7)\n\n";
        assert_eq!(
            source_link(body),
            Some(("GitHub issue", "https://b.invalid/7"))
        );
        assert_eq!(source_link("[Memo](https://b.invalid) then text"), None);
        assert_eq!(source_link("[x](ftp://b.invalid)"), None);
        assert_eq!(source_link("no link"), None);
    }

    #[test]
    fn hashes_text() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
