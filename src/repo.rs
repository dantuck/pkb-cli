//! Where the data repo is, and the entries in it.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::frontmatter;

pub struct Entry {
    /// relative to the data repo, with `/` separators
    pub path: String,
    pub fields: Map<String, Value>,
    pub body: String,
}

/// The current local time, as entries store it.
pub fn now_iso() -> String {
    chrono::Local::now()
        .format("%Y-%m-%dT%H:%M:%S%.6f%:z")
        .to_string()
}

/// Every entry with readable frontmatter.
pub fn entries(root: &Path) -> impl Iterator<Item = Entry> + '_ {
    markdown_files(root).into_iter().filter_map(|path| {
        let text = read_text(&root.join(&path)).ok()?;
        let (fields, body) = frontmatter::parse(&text).ok()?;
        Some(Entry { path, fields, body })
    })
}

pub fn find(root: &Path, id: &str) -> Option<Entry> {
    entries(root).find(|entry| entry.fields.get("id").and_then(Value::as_str) == Some(id))
}

pub fn ids(root: &Path) -> HashSet<String> {
    entries(root)
        .filter_map(|entry| entry.fields.get("id")?.as_str().map(String::from))
        .collect()
}

const CONTENT_DIRS: [&str; 8] = [
    "tutorials",
    "how-to",
    "reference",
    "explanation",
    "notes",
    "journal",
    "inbox",
    "sources",
];

/// The data repo for `start`: the nearest folder holding `.pkb/`, else the central `~/.pkb`.
pub fn find_root(start: &Path, home: &Path) -> Option<PathBuf> {
    let central = home.join(".pkb");
    if start.starts_with(&central) {
        return Some(central);
    }
    // `home` always "holds .pkb" (the central kb), so it is not a repo of its own
    start
        .ancestors()
        .find(|dir| *dir != home && dir.join(".pkb").is_dir())
        .map(Path::to_path_buf)
        .or_else(|| central.is_dir().then_some(central))
}

/// Every markdown file in the content folders, as paths relative to `root` with `/` separators.
pub fn markdown_files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for dir in CONTENT_DIRS {
        walk(&root.join(dir), dir, &mut found);
    }
    found
}

/// Files of a folder, then its subfolders, each by name. Links to folders are not followed.
fn walk(dir: &Path, relative: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    let mut folders = Vec::new();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{relative}/{name}");
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            folders.push((entry.path(), path));
        } else if name.ends_with(".md") && !entry.path().is_dir() {
            found.push(path);
        }
    }
    for (folder, path) in folders {
        walk(&folder, &path, found);
    }
}

/// An exclusive lock on `path`, held until the file is dropped. The same lock Python `kb` takes.
pub fn lock(path: &Path) -> std::io::Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

/// A file's text with `\r\n` and `\r` read as `\n`, as Python reads it.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(path)?
        .replace("\r\n", "\n")
        .replace('\r', "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    #[test]
    fn root_is_the_nearest_folder_with_pkb_else_the_central_one() {
        let dir = TestDir::new();
        let (home, repo) = (dir.path("home"), dir.path("home/work/repo"));
        dir.file("home/work/repo/.pkb/config.yml", "");
        dir.file("home/work/repo/how-to/a.md", "");
        dir.file("elsewhere/x", "");
        assert_eq!(find_root(&repo.join("how-to"), &home), Some(repo));
        assert_eq!(find_root(&dir.path("elsewhere"), &home), None);
        dir.file("home/.pkb/how-to/b.md", "");
        let central = home.join(".pkb");
        // home "holds .pkb" but is not a repo itself
        assert_eq!(find_root(&home.join("work"), &home), Some(central.clone()));
        assert_eq!(find_root(&central.join("how-to"), &home), Some(central));
    }

    #[test]
    fn lists_markdown_in_content_folders_only() {
        let dir = TestDir::new();
        for path in [
            "how-to/b.md",
            "how-to/a.md",
            "how-to/deep/c.md",
            "inbox/d.md",
            "how-to/e.txt",
            "other/f.md",
        ] {
            dir.file(path, "");
        }
        assert_eq!(
            markdown_files(&dir.path("")),
            [
                "how-to/a.md",
                "how-to/b.md",
                "how-to/deep/c.md",
                "inbox/d.md"
            ]
        );
    }

    #[test]
    fn reads_any_line_ending() {
        let dir = TestDir::new();
        dir.file("a", "1\r\n2\r3\n");
        assert_eq!(read_text(&dir.path("a")).unwrap(), "1\n2\n3\n");
    }
}
