//! Keyword search over the index.
use std::collections::HashMap;
use std::path::Path;

use regex::Regex;
use rusqlite::functions::FunctionFlags;
use rusqlite::{params_from_iter, Connection};

use crate::new::OWN_TYPES;
use crate::{index, semantic};

const OWN: &str = "('tutorial', 'how-to', 'reference', 'explanation', 'note')";
const LIMIT: usize = 50;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// Bare words match as prefixes; anything already using FTS5 syntax is left alone.
fn autoprefix(query: &str) -> String {
    let tokens = regex(r#""[^"]*"|\S+"#);
    let words: Vec<String> = tokens
        .find_iter(query)
        .map(|found| {
            let token = found.as_str();
            let syntax = token.starts_with('"')
                || ["AND", "OR", "NOT", "NEAR"].contains(&token.to_uppercase().as_str())
                || token.contains(['*', '(', ')', ':', '^']);
            if syntax {
                token.to_string()
            } else {
                format!("{token}*")
            }
        })
        .collect();
    words.join(" ")
}

/// The words of a query FTS5 rejected, each as a quoted prefix.
fn literal(query: &str) -> String {
    let words: Vec<String> = regex(r"\w+")
        .find_iter(query)
        .map(|w| format!("\"{}\"*", w.as_str()))
        .collect();
    words.join(" ")
}

/// Whether the space-separated `tags` include `tag`, ignoring case.
fn has_tag(tags: &str, tag: &str) -> bool {
    format!(" {} ", tags.to_lowercase()).contains(&format!(" {} ", tag.to_lowercase()))
}

/// One plain line of `body`, starting a little before the first word of `query` in it.
pub fn excerpt(body: &str, query: &str) -> String {
    const WIDTH: usize = 140;
    let text = regex(r"^#{1,6}\s+\S.*(?:\n+|$)").replace(body.trim_start_matches('\n'), "");
    let text = regex(r"!?\[([^\]]*)\]\([^)]*\)").replace_all(&text, "$1"); // links and images -> their text
    let text = regex(r"(?m)^\s*(?:#{1,6}|>|[-*]|\d+\.)\s+(?:\[[ xX]\]\s+)?").replace_all(&text, ""); // markers
    let text = regex(r"(?m)^\s*(?:```.*|[|:\s-]*-{3,}[|:\s-]*)$").replace_all(&text, ""); // fences, table rules
    let text = regex(r"[`|]|\*\*").replace_all(&text, " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    let lowered = text.to_lowercase();
    let at = regex(r"\w+")
        .find_iter(&query.to_lowercase())
        .filter(|term| !["and", "or", "not", "near"].contains(&term.as_str()))
        .filter_map(|term| {
            lowered
                .find(term.as_str())
                .map(|byte| lowered[..byte].chars().count())
        })
        .min()
        .unwrap_or(0);
    let chars: Vec<char> = text.chars().collect();
    let start = match at {
        0..=40 => 0,
        _ => chars[..at - 40]
            .iter()
            .rposition(|c| *c == ' ')
            .map_or(0, |space| space + 1),
    };
    let end = (start + WIDTH).min(chars.len());
    let mut cut: String = chars[start..end].iter().collect();
    if end < chars.len() {
        if let Some((whole, _)) = cut.rsplit_once(' ') {
            cut = format!("{whole}…");
        }
    }
    if start > 0 {
        cut.insert(0, '…');
    }
    cut
}

pub struct Row {
    pub id: String,
    pub title: Option<String>,
    pub kind: String,
    pub path: String,
    pub updated: Option<String>,
}

pub struct Query<'a> {
    pub text: &'a str,
    pub kind: Option<&'a str>,
    pub tag: Option<&'a str>,
    /// include journal, inbox and sources
    pub all: bool,
    pub mode: Mode,
}

/// By words, by meaning, or both where meaning search can run.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Auto,
    Keyword,
    Meaning,
}

fn rows(db: &Connection, sql: &str, values: &[String]) -> rusqlite::Result<Vec<Row>> {
    db.prepare(sql)?
        .query_map(params_from_iter(values), |row| {
            Ok(Row {
                id: row.get(0)?,
                title: row.get(1)?,
                kind: row.get(2)?,
                path: row.get(3)?,
                updated: row.get(4)?,
            })
        })?
        .collect()
}

fn matching(db: &Connection, expression: String, query: &Query) -> rusqlite::Result<Vec<Row>> {
    let mut wheres = vec!["fts MATCH ?".to_string()];
    let mut values = vec![expression];
    if !query.all {
        wheres.push(format!("fts.type IN {OWN}"));
    }
    if let Some(kind) = query.kind {
        wheres.push("fts.type = ?".into());
        values.push(kind.into());
    }
    // quoting was once the only way to search a hyphenated tag
    if let Some(tag) = query
        .tag
        .map(|tag| tag.trim_matches('"'))
        .filter(|tag| !tag.is_empty())
    {
        wheres.push("has_tag(f.tags, ?)".into());
        values.push(tag.into());
    }
    let sql = format!(
        "SELECT f.id, f.title, f.type, f.path, f.updated, bm25(fts) AS rank FROM fts JOIN files f ON f.id = fts.id \
         WHERE {} ORDER BY rank LIMIT {LIMIT}",
        wheres.join(" AND ")
    );
    rows(db, &sql, &values)
}

fn open(root: &Path) -> Result<Connection, String> {
    let db = index::open(root).map_err(|error| match index::is_corrupt(&error) {
        true => format!("the search index is corrupt ({error}) -- run `kb index` to rebuild it"),
        false => format!("search error: {error}"),
    })?;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("has_tag", 2, flags, |args| {
        let tags: Option<String> = args.get(0)?;
        Ok(has_tag(
            tags.as_deref().unwrap_or_default(),
            &args.get::<String>(1)?,
        ))
    })
    .map_err(|error| error.to_string())?;
    Ok(db)
}

/// The model to rank by, building any missing vectors first; None if switched off. Nothing is
/// downloaded.
fn meaning(
    root: &Path,
    db: &Connection,
    notes: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let Some(model) = semantic::model(root) else {
        return Ok(None);
    };
    semantic::dir(&model, false)?;
    let state = semantic::state(db, &model).map_err(|error| error.to_string())?;
    if !state.current {
        notes.push(format!(
            "building the semantic index ({} entries)...",
            state.total
        ));
        let built = index::update(root, false)?;
        if let Some(why) = built.skipped {
            return Err(why);
        }
    }
    Ok(Some(model))
}

/// The rows for `ids`, in their order, taking those already `found`.
fn rows_for(db: &Connection, ids: &[String], mut found: Vec<Row>) -> Result<Vec<Row>, String> {
    let sql = "SELECT id, title, type, path, updated FROM files WHERE id = ?";
    let mut out = Vec::new();
    for id in ids {
        match found.iter().position(|row| row.id == *id) {
            Some(at) => out.push(found.swap_remove(at)),
            None => out.extend(
                rows(db, sql, std::slice::from_ref(id)).map_err(|error| error.to_string())?,
            ),
        }
    }
    Ok(out)
}

/// Best matches first, or None if there is no index. What is worth telling the person goes in
/// `notes`.
pub fn search(
    root: &Path,
    query: &Query,
    notes: &mut Vec<String>,
) -> Result<Option<Vec<Row>>, String> {
    if !index::file(root).exists() {
        return Ok(None);
    }
    let db = open(root)?;
    let by_words =
        || with_literal_fallback(query.text, |expression| matching(&db, expression, query));
    let wanted = |kind: &str, tags: &str| {
        let kind_fits = match query.kind {
            Some(wanted) => kind == wanted,
            None => query.all || OWN_TYPES.contains(&kind),
        };
        let tag = query
            .tag
            .map(|tag| tag.trim_matches('"'))
            .filter(|tag| !tag.is_empty());
        kind_fits && tag.is_none_or(|tag| has_tag(tags, tag))
    };
    let ranked = match query.mode {
        Mode::Keyword => Ok(None),
        _ => meaning(root, &db, notes).and_then(|model| match model {
            Some(model) => semantic::rank(&db, &model, query.text, wanted, LIMIT).map(Some),
            None if query.mode == Mode::Meaning => {
                Err("it's switched off (`semantic.enabled: false` in .pkb/config.yml)".into())
            }
            None => Ok(None),
        }),
    };
    let ranked = match ranked {
        Ok(ranked) => ranked,
        Err(why) if query.mode == Mode::Meaning => {
            return Err(format!("semantic search unavailable: {why}"))
        }
        Err(why) => {
            notes.push(format!(
                "semantic search unavailable, using keyword only: {why}"
            ));
            None
        }
    };
    let words_failed = |error| format!("search error: {error}");
    let Some(mut ids) = ranked else {
        return by_words().map(Some).map_err(words_failed);
    };
    let mut found = Vec::new();
    if query.mode == Mode::Auto {
        match by_words() {
            Ok(rows) => found = rows,
            // what isn't a valid keyword query can still be a fine question
            Err(error) if ids.is_empty() => return Err(words_failed(error)),
            Err(_) => {}
        }
        let words: Vec<String> = found.iter().map(|row| row.id.clone()).collect();
        ids = semantic::fuse(&words, &ids);
        ids.truncate(LIMIT);
    }
    rows_for(&db, &ids, found).map(Some)
}

/// Search with bare words as prefixes, and as plain words if that isn't valid FTS5.
pub fn with_literal_fallback<T>(
    query: &str,
    mut run: impl FnMut(String) -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    let first = autoprefix(query);
    run(first.clone()).or_else(|error| {
        let words = literal(query);
        if words.is_empty() || words == first {
            return Err(error);
        }
        run(words)
    })
}

/// The core notes last changed, newest first, or None if there is no index.
pub fn recent(root: &Path, limit: i64) -> Result<Option<Vec<Row>>, String> {
    if !index::file(root).exists() {
        return Ok(None);
    }
    let db = open(root)?;
    let sql = format!(
        "SELECT id, title, type, path, updated FROM files WHERE type IN {OWN} ORDER BY updated DESC, id DESC LIMIT {}",
        limit.max(0)
    );
    rows(&db, &sql, &[])
        .map(Some)
        .map_err(|error| error.to_string())
}

/// The indexed body of each of these entries, for excerpts.
pub fn bodies(root: &Path, found: &[Row]) -> Result<HashMap<String, String>, String> {
    let db = open(root)?;
    let mut statement = db
        .prepare("SELECT body FROM fts WHERE id = ?")
        .map_err(|error| error.to_string())?;
    Ok(found
        .iter()
        .filter_map(|row| {
            Some((
                row.id.clone(),
                statement.query_row([&row.id], |r| r.get(0)).ok()?,
            ))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_bare_words_only() {
        assert_eq!(
            autoprefix(r#"dar "a b" OR title:x y*"#),
            r#"dar* "a b" OR title:x y*"#
        );
    }

    #[test]
    fn literal_terms() {
        assert_eq!(literal(r#"a-b "c"#), r#""a"* "b"* "c"*"#);
    }

    #[test]
    fn whole_tags() {
        assert!(has_tag("Ops home-lab", "ops"));
        assert!(has_tag("Ops home-lab", "HOME-LAB"));
        assert!(!has_tag("Ops home-lab", "home"));
    }

    #[test]
    fn excerpts_are_plain_text() {
        let body = "\n# Title\n\n> see ![a pic](x.png) and [docs](y)\n\n```sh\n- [x] **done** `now`\n```\n";
        assert_eq!(excerpt(body, ""), "see a pic and docs done now");
    }

    #[test]
    fn excerpts_start_near_the_match() {
        let body = format!("{} needle {}", "word ".repeat(30), "tail ".repeat(40));
        let got = excerpt(&body, "needle");
        assert!(
            got.starts_with("…word") && got.ends_with('…') && got.contains("needle"),
            "{got}"
        );
        assert!(got.chars().count() <= 142);
    }
}
