//! A data repo's .pkb/config.yml, over kb's defaults.
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::{frontmatter, repo};

fn value(text: &str) -> Value {
    if let Some(inner) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        return match inner.trim().is_empty() {
            true => json!([]),
            false => inner.split(',').map(frontmatter::scalar).collect(),
        };
    }
    match frontmatter::scalar(text) {
        Value::String(text) if text.eq_ignore_ascii_case("true") => true.into(),
        Value::String(text) if text.eq_ignore_ascii_case("false") => false.into(),
        Value::String(text) if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) => text
            .parse::<u64>()
            .map_or_else(|_| text.into(), Value::from),
        other => other,
    }
}

/// Indented `key: value` lines; a key with no value opens a section.
fn parse(text: &str) -> Map<String, Value> {
    // the open sections, outermost first: (indent, name)
    let mut open: Vec<(usize, String)> = Vec::new();
    let mut out = Map::new();
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let (key, rest) = line.split_once(':').unwrap_or((line, ""));
        let (key, rest) = (key.trim().to_string(), rest.trim());
        open.retain(|(at, _)| *at < indent);
        let parent = open.iter().try_fold(&mut out, |map, (_, name)| {
            map.get_mut(name)?.as_object_mut()
        });
        let Some(parent) = parent else {
            continue;
        };
        if rest.is_empty() {
            parent.insert(key.clone(), json!({}));
            open.push((indent, key));
        } else {
            parent.insert(key, value(rest));
        }
    }
    out
}

/// Override `base`, keeping its sections: a section replaced by something else is ignored.
fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(section) if section.is_object() => merge(section, value),
                    _ => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) if !base.is_object() => *base = over,
        _ => {}
    }
}

/// The settings of the data repo at `root`.
pub fn load(root: &Path) -> Value {
    let mut settings = json!({"sync": {
        "memos": {"base_url_env": "PKB_MEMOS_URL", "token_env": "PKB_MEMOS_TOKEN", "inbox_min_length": 280},
        "gitlab": {"project_env": "PKB_GITLAB_PROJECT", "inbox_all_issues": true},
        "github": {"repo_env": "PKB_GITHUB_REPO", "inbox_all_issues": true},
        "beads": {"cli": "bd", "inbox_all": false}}});
    if let Ok(text) = repo::read_text(&root.join(".pkb/config.yml")) {
        merge(&mut settings, Value::Object(parse(&text)));
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sections_nest_by_indentation() {
        let text = "# c\nauto_push: True\nsync:\n  memos:\n    inbox_min_length: 5\n  gitlab:\n    project_env: \"X\"\nn: null\n";
        let expected = json!({"auto_push": true, "n": null,
                              "sync": {"memos": {"inbox_min_length": 5}, "gitlab": {"project_env": "X"}}});
        assert_eq!(Value::Object(parse(text)), expected);
    }
}
