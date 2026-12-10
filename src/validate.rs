//! `kb validate`: frontmatter, id and link integrity across the data repo.
use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value};

use crate::{frontmatter, repo};

const REQUIRED: [&str; 9] = [
    "id",
    "created",
    "updated",
    "type",
    "extension",
    "source",
    "tags",
    "links",
    "title",
];
const CORE_TYPES: [&str; 4] = ["tutorial", "how-to", "reference", "explanation"];
const EXTENSION_TYPES: [&str; 3] = ["journal", "inbox", "source"];
const SOURCES: [&str; 5] = ["manual", "beads", "github", "gitlab", "memos"];

/// (file, what is wrong with it), per-file problems first, then broken links.
pub fn validate(root: &Path) -> Vec<(String, String)> {
    let mut errors = Vec::new();
    let mut ids: HashMap<String, String> = HashMap::new(); // id -> first file with it
    let mut entries = Vec::new();

    for path in repo::markdown_files(root) {
        let parsed = repo::read_text(&root.join(&path))
            .map_err(|error| error.to_string())
            .and_then(|text| frontmatter::parse(&text).map_err(str::to_string));
        match parsed {
            Err(why) => errors.push((path, format!("malformed frontmatter: {why}"))),
            Ok((fields, _)) => {
                for message in check(&path, &fields, &mut ids) {
                    errors.push((path.clone(), message));
                }
                entries.push((path, fields));
            }
        }
    }

    for (path, fields) in entries {
        // like Python, a `links` that is a bare string is read one character at a time
        let targets: Vec<String> = match fields.get("links") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect(),
            Some(Value::String(text)) => text.chars().map(String::from).collect(),
            _ => Vec::new(),
        };
        for target in targets {
            if !target.is_empty() && !ids.contains_key(&target) {
                let message = format!("broken link: '{target}' does not resolve to any entry id");
                errors.push((path.clone(), message));
            }
        }
    }
    errors
}

fn check(
    path: &str,
    fields: &Map<String, Value>,
    ids: &mut HashMap<String, String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    let get = |key| fields.get(key).unwrap_or(&Value::Null);

    for field in REQUIRED {
        if !fields.contains_key(field) {
            errors.push(format!("missing required field '{field}'"));
        }
    }
    if !fields.contains_key("source_id") {
        errors.push("missing required field 'source_id' (use null for manual entries)".into());
    }

    let kind = get("type").as_str().unwrap_or_default();
    let core = CORE_TYPES.contains(&kind);
    if !core && !EXTENSION_TYPES.contains(&kind) {
        let all: Vec<String> = CORE_TYPES
            .iter()
            .chain(&EXTENSION_TYPES)
            .map(|t| format!("'{t}'"))
            .collect();
        errors.push(format!(
            "invalid type '{}', must be one of ({})",
            text(get("type")),
            all.join(", ")
        ));
    } else {
        let extension = get("extension");
        if core && !extension.is_null() {
            errors.push(format!(
                "type '{kind}' is core Diataxis content, extension must be null, got '{}'",
                text(extension)
            ));
        } else if !core && extension.as_str() != Some(kind) {
            errors.push(format!(
                "type '{kind}' requires extension == '{kind}', got '{}'",
                text(extension)
            ));
        }
        let folder = match kind {
            "tutorial" => "tutorials",
            "source" => "sources",
            other => other,
        };
        let found = path.split('/').next().unwrap_or("?");
        if found != folder {
            errors.push(format!(
                "type '{kind}' must live under '{folder}/', found in '{found}/'"
            ));
        }
    }

    if !get("source")
        .as_str()
        .is_some_and(|source| SOURCES.contains(&source))
    {
        let all: Vec<String> = SOURCES.iter().map(|s| format!("'{s}'")).collect();
        errors.push(format!(
            "invalid source '{}', must be one of ({})",
            text(get("source")),
            all.join(", ")
        ));
    }

    let id = text(get("id"));
    if !get("id").as_str().is_some_and(is_id) {
        errors.push(format!(
            "id '{id}' does not match pattern YYYY-MM-DD-HHMM[-n]"
        ));
    } else if let Some(first) = ids.get(&id) {
        errors.push(format!("duplicate id '{id}' (also used by {first})"));
    } else {
        ids.insert(id, path.to_string());
    }
    errors
}

/// YYYY-MM-DD-HHMM, optionally followed by -n.
fn is_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    let digits = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    matches!(parts.len(), 4 | 5)
        && parts.iter().all(digits)
        && parts
            .iter()
            .zip([4, 2, 2, 4])
            .all(|(part, length)| part.len() == length)
}

/// A value as Python's messages print it.
fn text(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::String(text) => text.clone(),
        Value::Array(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| match item {
                    Value::String(text) => format!("'{text}'"),
                    _ => "None".into(),
                })
                .collect();
            format!("[{}]", items.join(", "))
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::validate;
    use crate::testdir::TestDir;

    fn entry(id: &str, kind: &str, extension: &str, links: &str) -> String {
        format!("---\nid: {id}\ncreated: x\nupdated: x\ntype: {kind}\nextension: {extension}\nsource: manual\nsource_id: null\ntags: []\nlinks: {links}\ntitle: t\n---\n")
    }

    fn messages(dir: &TestDir) -> Vec<String> {
        validate(&dir.path(""))
            .into_iter()
            .map(|(path, message)| format!("{path}: {message}"))
            .collect()
    }

    #[test]
    fn accepts_good_entries() {
        let dir = TestDir::new();
        dir.file(
            "how-to/a.md",
            &entry("2026-01-02-0900", "how-to", "null", "[]"),
        );
        dir.file(
            "inbox/b.md",
            &entry("2026-01-02-0900-12", "inbox", "inbox", "[2026-01-02-0900]"),
        );
        assert_eq!(messages(&dir), Vec::<String>::new());
    }

    #[test]
    fn names_each_problem() {
        let dir = TestDir::new();
        dir.file(
            "how-to/a.md",
            &entry("2026-1-2", "inbox", "null", "[1999-01-01-0000]"),
        );
        assert_eq!(
            messages(&dir),
            [
                "how-to/a.md: type 'inbox' requires extension == 'inbox', got 'None'",
                "how-to/a.md: type 'inbox' must live under 'inbox/', found in 'how-to/'",
                "how-to/a.md: id '2026-1-2' does not match pattern YYYY-MM-DD-HHMM[-n]",
                "how-to/a.md: broken link: '1999-01-01-0000' does not resolve to any entry id",
            ]
        );
    }

    #[test]
    fn an_absent_or_empty_id_is_reported_as_python_does() {
        let dir = TestDir::new();
        dir.file("how-to/a.md", "---\nlinks: []\n---\n");
        assert!(messages(&dir).contains(
            &"how-to/a.md: id 'None' does not match pattern YYYY-MM-DD-HHMM[-n]".to_string()
        ));
    }
}
