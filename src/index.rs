//! The FTS5 search index in .pkb/fts.db: a cache of the entries, shared with Python `kb`.
use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, ErrorCode};
use serde_json::Value;

use crate::{git, modify, repo, semantic};

/// The same schema Python `kb` creates.
const SCHEMA: &str = include_str!("../pkb_cli/templates/schema.sql");

#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub added: usize,
    pub updated: usize,
    pub pruned: usize,
    pub unchanged: usize,
    pub embedded: usize,
    /// why there are no vectors, when there should be
    pub skipped: Option<String>,
}

pub fn file(root: &Path) -> std::path::PathBuf {
    root.join(".pkb/fts.db")
}

/// Open the index, creating it if needed.
pub fn open(root: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(file(root))?;
    db.execute_batch(SCHEMA)?;
    Ok(db)
}

pub fn is_corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

/// Open the index, replacing a corrupt one: it only holds what the files already say.
fn open_or_rebuild(root: &Path) -> rusqlite::Result<Connection> {
    match open(root) {
        Err(error) if is_corrupt(&error) => {
            println!("warning: the search index was corrupt ({error}); rebuilding it");
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let _ = std::fs::remove_file(root.join(format!(".pkb/fts.db{suffix}")));
            }
            open(root)
        }
        opened => opened,
    }
}

/// A frontmatter value as it is stored.
fn column(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// Bring the index in line with the files. An entry is re-read when its path or `updated` changed.
pub fn update(root: &Path, full: bool) -> Result<Counts, String> {
    write(root, full, false).map_err(|error| error.to_string())
}

/// `update` for `kb index` and `kb setup`, which may download a missing embedding model.
pub fn update_fetching(root: &Path, full: bool) -> Result<Counts, String> {
    write(root, full, true).map_err(|error| error.to_string())
}

fn write(root: &Path, full: bool, fetch: bool) -> rusqlite::Result<Counts> {
    let mut db = open_or_rebuild(root)?;
    let tx = db.transaction()?;
    if full {
        tx.execute_batch("DELETE FROM fts; DELETE FROM files;")?;
    }
    let indexed: HashMap<String, (String, String)> = tx
        .prepare("SELECT id, path, indexed_updated FROM files")?
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;

    let model = semantic::model(root);
    let mut wanted = Vec::new(); // id and text to embed
    let (mut counts, mut seen) = (Counts::default(), HashSet::new());
    for entry in repo::entries(root) {
        let get = |key| column(entry.fields.get(key));
        // `kb validate` reports what is missing
        let (Some(id), Some(_)) = (
            get("id").filter(|id| !id.is_empty()),
            get("type").filter(|kind| !kind.is_empty()),
        ) else {
            continue;
        };
        seen.insert(id.clone());
        if model.is_some() {
            let tags = modify::list(&entry.fields, "tags").join(" ");
            let text = [get("title").unwrap_or_default(), tags, entry.body.clone()].join("\n");
            wanted.push((id.clone(), text));
        }
        let stamp = get("updated").unwrap_or_default();
        let previous = indexed.get(&id);
        if previous.is_some_and(|(path, updated)| *path == entry.path && *updated == stamp) {
            counts.unchanged += 1;
            continue;
        }
        let tags = modify::list(&entry.fields, "tags").join(" ");
        tx.execute("DELETE FROM fts WHERE id = ?", [&id])?;
        tx.execute(
            "INSERT INTO fts (id, title, body, tags, type) VALUES (?, ?, ?, ?, ?)",
            params![
                id,
                get("title").unwrap_or_default(),
                entry.body,
                tags,
                get("type").unwrap_or_default()
            ],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO files (id, path, type, extension, source, source_id, created, updated, tags, title, \
             indexed_updated) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![id, entry.path, get("type"), get("extension"), get("source"), get("source_id"), get("created"),
                    get("updated"), tags, get("title"), stamp],
        )?;
        match previous {
            Some(_) => counts.updated += 1,
            None => counts.added += 1,
        }
    }
    for id in indexed.keys().filter(|id| !seen.contains(*id)) {
        tx.execute("DELETE FROM fts WHERE id = ?", [id])?;
        tx.execute("DELETE FROM files WHERE id = ?", [id])?;
        counts.pruned += 1;
    }
    tx.commit()?;
    // the keyword index is saved: a missing model must not fail a write
    if let Some(model) = model {
        // fetched even with nothing to embed, so that searching works afterwards
        let ready = match fetch {
            true => semantic::dir(&model, true).map(drop),
            false => Ok(()),
        };
        match ready.and_then(|()| semantic::sync(&mut db, &model, &wanted)) {
            Ok(embedded) => counts.embedded = embedded,
            Err(why) => counts.skipped = Some(why),
        }
    }
    Ok(counts)
}

/// After a write: bring the index up to date. A failure here must not fail the write.
pub fn refresh(root: &Path) {
    if let Err(error) = update(root, false) {
        eprintln!("warning: couldn't update the search index: {error}");
    }
}

/// What every change ends with: index it, then commit it.
pub fn saved(root: &Path, message: &str) {
    refresh(root);
    git::autocommit(root, message);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn entry(dir: &TestDir, id: &str, updated: &str) {
        let text = format!("---\nid: {id}\ntype: how-to\nupdated: {updated}\ntags: [a, b]\ntitle: t\n---\n\nwords\n");
        dir.file(&format!("how-to/{id}.md"), &text);
    }

    #[test]
    fn counts_added_changed_and_removed_entries() {
        let dir = TestDir::new();
        let root = dir.path("");
        // whatever model this machine has cached must not take part
        dir.file(".pkb/config.yml", "semantic:\n  enabled: false\n");
        entry(&dir, "one", "1");
        entry(&dir, "two", "1");
        assert_eq!(
            update(&root, false),
            Ok(Counts {
                added: 2,
                ..Counts::default()
            })
        );
        entry(&dir, "one", "2");
        std::fs::remove_file(dir.path("how-to/two.md")).unwrap();
        assert_eq!(
            update(&root, false),
            Ok(Counts {
                updated: 1,
                pruned: 1,
                ..Counts::default()
            })
        );
        assert_eq!(
            update(&root, false),
            Ok(Counts {
                unchanged: 1,
                ..Counts::default()
            })
        );
        assert_eq!(
            update(&root, true),
            Ok(Counts {
                added: 1,
                ..Counts::default()
            })
        );
    }
}
