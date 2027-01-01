//! Rewriting an existing entry: tags, links and the body.
use std::path::Path;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::new::{folder, slugify, CORE_TYPES, OWN_TYPES};
use crate::{attach, frontmatter, index, repo};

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

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn missing(id: &str) -> String {
    format!("no entry with id '{id}'")
}

/// Synced mirrors are left read-only on disk; changing one would be undone by the next sync.
pub fn refuse_mirror(path: &Path, body: &str) -> Result<(), String> {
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
    let _lock = lock(&path)?;
    let (mut fields, mut body) = read(&path)?;
    let (changed, result) = change(&mut fields, &mut body)?;
    if changed {
        touch(&mut fields);
        write(&path, &fields, &body)?;
        index::saved(root, message);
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

/// Set the title and body that are given. With `expect`, only if the body's SHA-256 is still
/// that. Returns the title and body.
pub fn edit(
    root: &Path,
    id: &str,
    new_title: Option<&str>,
    new_body: Option<&str>,
    expect: Option<&str>,
) -> Result<(Value, String), String> {
    rewrite(root, id, &format!("edit: {id}"), |fields, body| {
        if expect.is_some_and(|hash| !hash.is_empty() && hash != sha256_hex(body.as_bytes())) {
            return Err("the entry changed since it was opened -- reopen it and edit again".into());
        }
        let mut changed = false;
        if let Some(title) =
            new_title.filter(|title| fields.get("title").and_then(Value::as_str) != Some(title))
        {
            fields.insert("title".into(), title.into());
            changed = true;
        }
        if let Some(text) = new_body.filter(|text| text != body) {
            *body = text.to_string();
            changed = true;
        }
        let title = fields.get("title").cloned().unwrap_or(Value::Null);
        Ok((changed, (title, body.clone())))
    })
}

/// Delete an entry. Returns its path and how many entries had their link to it removed.
/// `write`, for a file that may be read-only (a synced stub): open it for this one write, then
/// put its permissions back.
fn write_through_read_only(
    path: &Path,
    fields: &Map<String, Value>,
    body: &str,
) -> Result<(), String> {
    let saved = path.metadata().map_err(|e| e.to_string())?.permissions();
    if !saved.readonly() {
        return write(path, fields, body);
    }
    let mut open = saved.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        open.set_mode(saved.mode() | 0o200);
    }
    #[cfg(not(unix))]
    {
        #[allow(clippy::permissions_set_readonly_false)]
        open.set_readonly(false);
    }
    std::fs::set_permissions(path, open).map_err(|e| e.to_string())?;
    let done = write(path, fields, body);
    std::fs::set_permissions(path, saved).map_err(|e| e.to_string())?;
    done
}

pub fn delete(root: &Path, id: &str, force: bool) -> Result<(String, usize), String> {
    let (mut target, mut linking) = (None, Vec::new());
    for entry in repo::entries(root) {
        if entry.fields.get("id").and_then(Value::as_str) == Some(id) {
            target = Some(entry.path);
        } else if list(&entry.fields, "links").iter().any(|link| link == id) {
            linking.push(entry);
        }
    }
    let target = target.ok_or_else(|| missing(id))?;
    if !linking.is_empty() && !force {
        let ids: Vec<&str> = linking
            .iter()
            .map(|entry| {
                entry
                    .fields
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("None")
            })
            .collect();
        return Err(format!(
            "'{id}' is linked from {} entry(ies) ({}) -- pass --force to delete anyway (their links will be cleaned up)",
            linking.len(),
            ids.join(", ")
        ));
    }
    for entry in &linking {
        let path = root.join(&entry.path);
        let _lock = lock(&path)?;
        let (mut fields, body) = read(&path)?;
        let mut links = list(&fields, "links");
        links.retain(|link| link != id);
        fields.insert("links".into(), links.into());
        touch(&mut fields);
        write_through_read_only(&path, &fields, &body)?;
    }
    let path = root.join(&target);
    let _lock = lock(&path)?;
    std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    attach::remove_unlinked(root, id)?;
    index::saved(root, &format!("rm: {id}"));
    Ok((target, linking.len()))
}

/// Change a core entry's or kept note's type and/or title, moving the file to match. Returns its new path.
pub fn move_entry(
    root: &Path,
    id: &str,
    kind: Option<&str>,
    title: Option<&str>,
) -> Result<String, String> {
    if kind.is_none() && title.is_none() {
        return Err("need --type and/or --title".into());
    }
    let found = repo::find(root, id).ok_or_else(|| missing(id))?;
    let current = found
        .fields
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("None");
    if !OWN_TYPES.contains(&current) {
        return Err(format!(
            "'{id}' is type '{current}' -- kb mv only handles core content ({}); \
             inbox items use `kb inbox <id> promote`",
            CORE_TYPES.join(", ")
        ));
    }
    let path = root.join(&found.path);
    let _lock = lock(&path)?;
    let (mut fields, body) = read(&path)?;
    let old_title = fields
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let kind = kind.unwrap_or(current).to_string();
    let title = title
        .filter(|title| !title.is_empty())
        .unwrap_or(&old_title)
        .to_string();
    if kind == current && title == old_title {
        return Ok(found.path);
    }
    fields.insert("type".into(), kind.clone().into());
    if CORE_TYPES.contains(&kind.as_str()) {
        fields.insert("extension".into(), Value::Null);
    }
    fields.insert("title".into(), title.clone().into());
    touch(&mut fields);
    let new_path = format!("{}/{id}-{}.md", folder(&kind), slugify(&title));
    let target = root.join(&new_path);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    write(&target, &fields, &body)?;
    if new_path != found.path {
        std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    }
    index::saved(root, &format!("mv: {id} -> {kind}"));
    Ok(new_path)
}

pub fn lock(path: &Path) -> Result<std::fs::File, String> {
    let mut lock_path = path.as_os_str().to_owned();
    lock_path.push(".lock");
    repo::lock(Path::new(&lock_path)).map_err(|error| error.to_string())
}

pub fn read(path: &Path) -> Result<(Map<String, Value>, String), String> {
    let text = repo::read_text(path).map_err(|error| error.to_string())?;
    Ok(frontmatter::parse(&text)?)
}

pub fn write(path: &Path, fields: &Map<String, Value>, body: &str) -> Result<(), String> {
    let text = frontmatter::dump(fields) + "\n" + body.trim_start_matches('\n');
    std::fs::write(path, text)
        .map_err(|error| format!("couldn't write {}: {error}", path.display()))
}

pub fn touch(fields: &mut Map<String, Value>) {
    let now = repo::now_iso();
    fields.insert("updated".into(), now.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn entry(dir: &TestDir, path: &str, id: &str, links: &str) {
        let text =
            format!("---\nid: {id}\ntype: how-to\nlinks: {links}\ntitle: \"Old\"\n---\n\nbody\n");
        dir.file(path, &text);
    }

    #[test]
    fn delete_refuses_while_linked_unless_forced() {
        let dir = TestDir::new();
        entry(&dir, "how-to/a.md", "a", "[b, c]");
        entry(&dir, "how-to/b.md", "b", "[]");
        let root = dir.path("");
        assert!(delete(&root, "b", false)
            .unwrap_err()
            .starts_with("'b' is linked from 1 entry(ies) (a)"));
        assert!(root.join("how-to/b.md").exists());
        assert_eq!(delete(&root, "b", true), Ok(("how-to/b.md".to_string(), 1)));
        assert!(!root.join("how-to/b.md").exists());
        assert_eq!(
            list(&repo::find(&root, "a").unwrap().fields, "links"),
            ["c"]
        );
    }

    #[test]
    fn move_renames_the_file_after_the_new_title() {
        let dir = TestDir::new();
        entry(&dir, "how-to/a.md", "a", "[]");
        let root = dir.path("");
        let path = move_entry(&root, "a", Some("tutorial"), Some("New name")).unwrap();
        assert_eq!(path, "tutorials/a-new-name.md");
        assert!(!root.join("how-to/a.md").exists());
        let moved = repo::find(&root, "a").unwrap();
        assert_eq!((moved.path, moved.body.as_str()), (path, "\nbody\n"));
        assert_eq!(
            move_entry(&root, "a", None, None).unwrap_err(),
            "need --type and/or --title"
        );
    }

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
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
