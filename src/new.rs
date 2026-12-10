//! `kb new`: create a core entry.
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde_json::json;

use crate::{frontmatter, git, repo};

pub struct NewEntry<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub tags: Option<&'a str>,
    pub links: Option<&'a str>,
    pub body: Option<&'a str>,
}

/// A comma-separated list without blanks or repeats.
fn clean_list(items: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty() && seen.insert(*item))
        .map(String::from)
        .collect()
}

fn slugify(title: &str) -> String {
    let words: Vec<String> = title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect();
    let slug: String = words.join("-").chars().take(60).collect();
    if slug.is_empty() {
        "untitled".into()
    } else {
        slug
    }
}

/// `stamp` (YYYY-MM-DD-HHMM), with -1, -2, ... if it is taken.
fn free_id(stamp: &str, taken: &HashSet<String>) -> String {
    let mut id = stamp.to_string();
    let mut n = 0;
    while taken.contains(&id) {
        n += 1;
        id = format!("{stamp}-{n}");
    }
    id
}

fn existing_ids(root: &Path) -> HashSet<String> {
    repo::markdown_files(root)
        .iter()
        .filter_map(|path| repo::read_text(&root.join(path)).ok())
        .filter_map(|text| frontmatter::parse(&text).ok())
        .filter_map(|(fields, _)| fields.get("id")?.as_str().map(String::from))
        .collect()
}

/// Write the entry and commit it. Returns (id, path relative to `root`).
pub fn create(root: &Path, entry: &NewEntry) -> Result<(String, String), String> {
    let (tags, links) = (clean_list(entry.tags), clean_list(entry.links));
    let io = |error: std::io::Error| error.to_string();

    // one writer at a time from reading the ids to writing the file, Python `kb` included
    fs::create_dir_all(root.join(".pkb")).map_err(io)?;
    let _lock = repo::lock(&root.join(".pkb/entry-new.lock")).map_err(io)?;
    let ids = existing_ids(root);
    let unknown: Vec<&str> = links
        .iter()
        .filter(|id| !ids.contains(*id))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "unknown link target id(s), not found in this repo: {}",
            unknown.join(", ")
        ));
    }

    let clock = chrono::Local::now();
    let id = free_id(&clock.format("%Y-%m-%d-%H%M").to_string(), &ids);
    let now = clock.format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string();
    let fields = json!({"id": id, "created": now, "updated": now, "type": entry.kind, "extension": null,
                        "source": "manual", "source_id": null, "tags": tags, "links": links,
                        "title": entry.title});
    let folder = if entry.kind == "tutorial" {
        "tutorials"
    } else {
        entry.kind
    };
    let path = format!("{folder}/{id}-{}.md", slugify(entry.title));
    let mut text = frontmatter::dump(fields.as_object().expect("an object"));
    text.push_str(&format!("\n# {}\n\n", entry.title));
    if let Some(body) = entry.body.filter(|body| !body.is_empty()) {
        text.push_str(&format!("{}\n", body.trim()));
    }
    fs::create_dir_all(root.join(folder)).map_err(io)?;
    fs::write(root.join(&path), text).map_err(io)?;
    // the search index is not ported yet: `kb index` picks the entry up
    git::autocommit(root, &format!("new {}: {}", entry.kind, entry.title));
    Ok((id, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_lists() {
        assert_eq!(clean_list(Some(" ops, vault ,ops,,")), ["ops", "vault"]);
        assert_eq!(clean_list(None), Vec::<String>::new());
    }

    #[test]
    fn slugs() {
        assert_eq!(slugify("Rotate: the  KEYS!"), "rotate-the-keys");
        assert_eq!(slugify("Caf\u{e9} 2"), "caf\u{e9}-2");
        assert_eq!(slugify("?!"), "untitled");
        assert_eq!(slugify(&"a".repeat(80)).len(), 60);
    }

    #[test]
    fn finds_a_free_id() {
        let taken: HashSet<String> = ["s".to_string(), "s-1".to_string()].into();
        assert_eq!(free_id("t", &taken), "t");
        assert_eq!(free_id("s", &taken), "s-2");
    }
}
