//! `kb attach`: files kept under assets/<entry id>/ and linked from their entry (spec 0008).
use std::fs;
use std::io::Write;
use std::path::Path;

use serde_json::Value;

use crate::{index, journal, modify, repo, settings};

const IMAGES: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "avif", "bmp",
];
const DEFAULT_MAX_MB: u64 = 10;

/// The entry to attach to.
pub enum Target<'a> {
    Id(&'a str),
    /// A day's journal entry, created if there is none.
    Day(chrono::NaiveDate),
}

pub struct Attached {
    /// Relative to the data repo.
    pub path: String,
    pub markdown: String,
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

/// `text` as (part of) a file name that needs no quoting in a Markdown link.
fn safe(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(80) {
        if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches(['.', '_']).to_string()
}

/// The stem and extension (with its dot) to keep a file under.
fn safe_name(source: &Path) -> (String, String) {
    let part = |part: Option<&std::ffi::OsStr>| safe(&part.unwrap_or_default().to_string_lossy());
    let stem = match part(source.file_stem()) {
        stem if stem.is_empty() => "attachment".into(),
        stem => stem,
    };
    match part(source.extension()) {
        extension if extension.is_empty() => (stem, extension),
        extension => (stem, format!(".{extension}")),
    }
}

/// Whether an entry's id can name a folder: ids come from frontmatter, which may be synced in.
fn folder_safe(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// The contents of `source`, if it is a file within the size limit.
fn read(source: &str, max_mb: u64) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(source).map_err(|error| format!("couldn't read {source}: {error}"))?;
    if !meta.is_file() {
        return Err(format!("not a file: {source}"));
    }
    if meta.len() > max_mb.saturating_mul(1024 * 1024) {
        return Err(format!(
            "{source} is over the {max_mb} MB limit (attach.max_mb in .pkb/config.yml)"
        ));
    }
    fs::read(source).map_err(|error| format!("couldn't read {source}: {error}"))
}

/// Write `bytes` into `folder` under a name nothing there has. Returns the name.
fn keep(folder: &Path, source: &Path, bytes: &[u8]) -> Result<String, String> {
    let (stem, extension) = safe_name(source);
    for n in 0.. {
        let name = match n {
            0 => format!("{stem}{extension}"),
            n => format!("{stem}-{n}{extension}"),
        };
        let path = folder.join(&name);
        match fs::File::options().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                return file.write_all(bytes).map(|()| name).map_err(|error| {
                    let _ = fs::remove_file(&path);
                    io(error)
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io(error)),
        }
    }
    unreachable!("some number is free")
}

fn link(id: &str, name: &str) -> Attached {
    let image = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| IMAGES.contains(&ext.to_ascii_lowercase().as_str()));
    let bang = if image { "!" } else { "" };
    Attached {
        path: format!("assets/{id}/{name}"),
        markdown: format!("{bang}[{name}](/assets/{id}/{name})"),
    }
}

/// Copy `sources` into the entry's folder and, with `append`, link them at its end. Nothing
/// changes unless every file can be attached. Returns the entry's id and what was attached.
pub fn attach(
    root: &Path,
    target: Target,
    sources: &[&str],
    append: bool,
) -> Result<(String, Vec<Attached>), String> {
    let max_mb = settings::load(root)["attach"]["max_mb"]
        .as_u64()
        .unwrap_or(DEFAULT_MAX_MB);
    let contents = sources
        .iter()
        .map(|source| read(source, max_mb))
        .collect::<Result<Vec<_>, _>>()?;

    let path = match target {
        Target::Day(day) => journal::ensure(root, day)?,
        Target::Id(id) => {
            let found = repo::find(root, id).ok_or_else(|| format!("no entry with id '{id}'"))?;
            root.join(found.path)
        }
    };
    let _lock = modify::lock(&path)?;
    let (mut fields, body) = modify::read(&path)?;
    modify::refuse_mirror(&path, &body)?;
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| folder_safe(id))
        .ok_or("the entry has no id that can name a folder")?
        .to_string();

    let folder = root.join("assets").join(&id);
    fs::create_dir_all(&folder).map_err(io)?;
    let mut attached = Vec::new();
    for (source, bytes) in sources.iter().zip(&contents) {
        match keep(&folder, Path::new(source), bytes) {
            Ok(name) => attached.push(link(&id, &name)),
            Err(error) => {
                for done in &attached {
                    let _ = fs::remove_file(root.join(&done.path));
                }
                return Err(error);
            }
        }
    }

    if append {
        let lines: Vec<&str> = attached.iter().map(|a| a.markdown.as_str()).collect();
        let lines = lines.join("\n");
        let body = if fields.get("type").and_then(Value::as_str) == Some("journal") {
            let time = chrono::Local::now().format("%H:%M").to_string();
            journal::appended(&body, &time, &lines)
        } else {
            format!("{}\n\n{lines}\n", body.trim_end_matches('\n'))
        };
        modify::touch(&mut fields);
        modify::write(&path, &fields, &body)?;
    }
    index::saved(root, &format!("attach: {id}"));
    Ok((id, attached))
}

/// Remove a deleted entry's files, unless another entry links to one of them.
pub fn remove_unlinked(root: &Path, id: &str) -> Result<(), String> {
    let folder = root.join("assets").join(id);
    if !folder_safe(id) || !folder.is_dir() {
        return Ok(());
    }
    let link = format!("(/assets/{id}/");
    if repo::entries(root).any(|entry| entry.body.contains(&link)) {
        return Ok(());
    }
    fs::remove_dir_all(folder).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(source: &str) -> String {
        let (stem, extension) = safe_name(Path::new(source));
        stem + &extension
    }

    #[test]
    fn names_are_safe_and_keep_their_extension() {
        assert_eq!(name("/a/shot.png"), "shot.png");
        assert_eq!(name("my notes (v2).pdf"), "my_notes_v2.pdf");
        assert_eq!(name("\u{622a}\u{56fe}.png"), "attachment.png");
        assert_eq!(name("/a/.env"), "env");
        assert_eq!(name("a/b.tar.gz"), "b.tar.gz");
        assert_eq!(name(&format!("{}.txt", "a".repeat(200))).len(), 84);
    }

    #[test]
    fn only_plain_ids_name_a_folder() {
        assert!(folder_safe("2026-09-01-1131-2"));
        for bad in ["", "..", ".x", "a/b", "a\\b", "a b"] {
            assert!(!folder_safe(bad), "{bad}");
        }
    }
}
