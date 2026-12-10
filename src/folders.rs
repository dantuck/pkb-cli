//! Documentation folders elsewhere on this machine, read in place and never written to.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use regex::Regex;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::new::CORE_TYPES;
use crate::{config, editor, search};

const FOLDERS: &str = "folders";
const IGNORED: &str = "folders_ignored";
const MAX_PAGES: usize = 3000;
const MAX_PAGE_BYTES: u64 = 2 * 1024 * 1024;
pub const SCAN_DEPTH: usize = 4;
const SKIP_DIRS: [&str; 6] = [
    "node_modules",
    "vendor",
    "target",
    "dist",
    "build",
    "__pycache__",
];
const SKIP_PAGES: [&str; 3] = ["_sidebar.md", "_navbar.md", "_coverpage.md"];

#[derive(Clone)]
pub struct Folder {
    pub name: String,
    pub path: String,
}

pub struct Page {
    pub id: String,
    pub project: String,
    /// relative to the docs root
    pub path: String,
    pub area: String,
    pub kind: Option<&'static str>,
    pub title: String,
    pub file: String,
    pub body: String,
}

// --------------------------------------------------------------------------- paths

/// Absolute, with links resolved for as much of the path as exists.
pub fn real(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if let Ok(found) = path.canonicalize() {
        // Windows' canonical form, which Python does not write
        let text = found.to_string_lossy();
        return text
            .strip_prefix(r"\\?\")
            .map_or_else(|| found.clone(), PathBuf::from);
    }
    match (path.parent(), path.components().next_back()) {
        (Some(parent), Some(Component::Normal(name))) => real(parent).join(name),
        (Some(parent), Some(Component::ParentDir)) => real(parent)
            .parent()
            .map_or_else(|| path.clone(), Path::to_path_buf),
        _ => path,
    }
}

/// `~` expanded and links resolved.
fn resolve_path(text: &str) -> PathBuf {
    match text.strip_prefix('~') {
        Some("") => real(&config::home()),
        Some(rest) if rest.starts_with('/') => real(&config::home().join(&rest[1..])),
        _ => real(Path::new(text)),
    }
}

/// `.` and `..` removed, without looking at the disk.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(out.pop()),
            part => out.push(part),
        }
    }
    out
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn skipped(name: &str) -> bool {
    name.starts_with('.') || SKIP_DIRS.contains(&name) || name == "venv"
}

fn inside(path: &Path, base: &Path) -> bool {
    real(path).starts_with(real(base))
}

// --------------------------------------------------------------------------- the folder list

pub fn list() -> Vec<Folder> {
    let saved = config::load();
    let folders = saved.get(FOLDERS).and_then(Value::as_array);
    folders
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(Folder {
                name: f.get("name")?.as_str()?.into(),
                path: f.get("path")?.as_str()?.into(),
            })
        })
        .collect()
}

pub fn get(name: &str) -> Option<Folder> {
    list().into_iter().find(|folder| folder.name == name)
}

pub fn ignored() -> Vec<String> {
    let saved = config::load();
    let paths = saved.get(IGNORED).and_then(Value::as_array);
    paths
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str().map(String::from))
        .collect()
}

fn save(folders: Option<Vec<Folder>>, ignore: Option<Vec<String>>) -> Result<(), String> {
    let mut saved = config::load();
    if let Some(mut folders) = folders {
        folders.sort_by(|a, b| a.name.cmp(&b.name));
        let folders = folders
            .iter()
            .map(|f| json!({"name": f.name, "path": f.path}))
            .collect();
        saved.insert(FOLDERS.into(), folders);
    }
    if let Some(mut ignore) = ignore {
        ignore.sort();
        ignore.dedup();
        saved.insert(IGNORED.into(), ignore.into());
    }
    config::save(saved)
}

fn default_name(path: &str) -> String {
    let parts: Vec<String> = Path::new(path)
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let generic = ["www", "docs", "doc", "app", "site", "web", "src"];
    let name = match parts.as_slice() {
        [.., parent, last] if generic.contains(&last.as_str()) => parent,
        [.., last] => last,
        [] => "folder",
    };
    let name = name
        .strip_prefix("www.")
        .filter(|rest| rest.find('.').is_some_and(|dot| dot > 0))
        .unwrap_or(name);
    let other = Regex::new("[^a-z0-9._-]+").expect("a valid pattern");
    let name = other.replace_all(name, "-");
    match name.trim_matches(['-', '.']) {
        "" => "folder".into(),
        name => name.into(),
    }
}

pub enum AddError {
    NameTaken(String),
    Other(String),
}

impl From<String> for AddError {
    fn from(message: String) -> Self {
        AddError::Other(message)
    }
}

impl AddError {
    pub fn message(self) -> String {
        match self {
            AddError::NameTaken(name) => {
                format!("a folder named '{name}' already exists: pick another with --name")
            }
            AddError::Other(message) => message,
        }
    }
}

/// Save a folder. Returns it with the number of pages it has.
pub fn add(path: &str, name: Option<&str>) -> Result<(Folder, usize), AddError> {
    let path = resolve_path(path);
    if !path.is_dir() {
        return Err(format!("not a directory: {}", path.display()).into());
    }
    if real(&config::home()).starts_with(&path) {
        return Err(format!(
            "{} is too broad: add a project or notes folder inside it",
            path.display()
        )
        .into());
    }
    let path = text(&path);
    let name = name.map_or_else(|| default_name(&path), String::from);
    let folder = Folder {
        name: name.clone(),
        path: path.clone(),
    };
    {
        let _lock = config::lock()?;
        let mut folders = list();
        if let Some(same) = folders.iter().find(|f| f.path == path) {
            return Err(format!("already added as '{}'", same.name).into());
        }
        let usable = Regex::new("^[A-Za-z0-9_][A-Za-z0-9._-]*$").expect("a valid pattern");
        if !usable.is_match(&name) {
            return Err(format!(
                "'{name}' is not a usable name: use letters, digits, '.', '_' or '-'"
            )
            .into());
        }
        if folders.iter().any(|f| f.name == name) {
            return Err(AddError::NameTaken(name));
        }
        folders.push(folder.clone());
        // adding a folder by hand overrides having ignored it
        let ignore = ignored().into_iter().filter(|p| *p != path).collect();
        save(Some(folders), Some(ignore))?;
    }
    let pages = page_files(&folder).len();
    Ok((folder, pages))
}

pub fn remove(name: &str) -> Result<(), String> {
    let _lock = config::lock()?;
    let mut folders = list();
    let count = folders.len();
    folders.retain(|f| f.name != name);
    if folders.len() == count {
        return Err(format!("no folder named '{name}'"));
    }
    save(Some(folders), None)
}

/// Keep a folder out of scans. Returns its path and the name it was listed under, if it was.
pub fn ignore(target: &str) -> Result<(String, Option<String>), String> {
    let _lock = config::lock()?;
    let mut folders = list();
    let path = match folders.iter().find(|f| f.name == target) {
        Some(named) => named.path.clone(),
        None => {
            let path = resolve_path(target);
            if !path.is_dir() {
                return Err(format!("no added folder or directory '{target}'"));
            }
            text(&path)
        }
    };
    let removed = folders
        .iter()
        .find(|f| f.path == path)
        .map(|f| f.name.clone());
    folders.retain(|f| f.path != path);
    let mut ignore = ignored();
    ignore.push(path.clone());
    save(Some(folders), Some(ignore))?;
    Ok((path, removed))
}

pub fn unignore(path: &str) -> Result<String, String> {
    let path = text(&resolve_path(path));
    let _lock = config::lock()?;
    let mut ignore = ignored();
    if !ignore.contains(&path) {
        return Err(format!("not ignored: {path}"));
    }
    ignore.retain(|p| *p != path);
    save(None, Some(ignore))?;
    Ok(path)
}

// --------------------------------------------------------------------------- pages

fn area_type(rel: &str) -> Option<&'static str> {
    let (first, _) = rel.split_once('/').unwrap_or((rel, ""));
    match first.to_lowercase().as_str() {
        "tutorial" | "tutorials" => Some("tutorial"),
        "how-to" | "how-tos" | "howto" | "howtos" | "how-to-guides" => Some("how-to"),
        "reference" | "references" => Some("reference"),
        "explanation" | "explanations" => Some("explanation"),
        _ => None,
    }
}

/// `path` below `root`, with "/" between the parts.
fn relative(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The names in `dir`, sorted: (directories not reached through a link, everything else).
fn listing(dir: &Path) -> (Vec<String>, Vec<String>) {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            dirs.push(name);
        } else {
            files.push(name);
        }
    }
    dirs.sort();
    files.sort();
    (dirs, files)
}

/// Markdown files below `top`; links leading outside `boundary` are left out.
fn markdown_under(top: &Path, boundary: &Path, limit: usize) -> Vec<PathBuf> {
    // linked folders are not walked, so below a `top` that is inside, only linked files need resolving
    let top_inside = inside(top, boundary);
    let (mut found, mut pending) = (Vec::new(), vec![top.to_path_buf()]);
    while let Some(dir) = pending.pop() {
        let (dirs, files) = listing(&dir);
        for name in files {
            let path = dir.join(&name);
            let lower = name.to_lowercase();
            let page = lower.ends_with(".md")
                && !name.starts_with('.')
                && !SKIP_PAGES.contains(&lower.as_str());
            if page
                && path.is_file()
                && ((top_inside && !path.is_symlink()) || inside(&path, boundary))
            {
                found.push(path);
                if found.len() >= limit {
                    return found;
                }
            }
        }
        // popped from the end, so pushed backwards
        pending.extend(
            dirs.iter()
                .rev()
                .filter(|d| !skipped(d))
                .map(|d| dir.join(d)),
        );
    }
    found
}

/// Where a folder's pages live: its docs/ when that holds markdown, else the folder itself.
fn docs_root(folder: &Folder) -> PathBuf {
    let path = PathBuf::from(&folder.path);
    let nested = path.join("docs");
    if markdown_under(&nested, &path, 1).is_empty() {
        path
    } else {
        nested
    }
}

fn page_files(folder: &Folder) -> Vec<PathBuf> {
    markdown_under(&docs_root(folder), Path::new(&folder.path), MAX_PAGES)
}

fn read(file: &Path) -> Option<String> {
    if std::fs::metadata(file).ok()?.len() > MAX_PAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(file).ok()?;
    Some(
        String::from_utf8_lossy(&bytes)
            .replace("\r\n", "\n")
            .replace('\r', "\n"),
    )
}

fn title(body: &str, file: &str) -> String {
    let heading = Regex::new(r"^#\s+(.+?)\s*#*\s*$").expect("a valid pattern");
    let markup = Regex::new(r"[`*]|\[([^\]]*)\]\([^)]*\)").expect("a valid pattern");
    let mut fenced = false;
    for line in body.split('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            if let Some(found) = heading.captures(line) {
                return markup.replace_all(&found[1], "$1").into_owned();
            }
        }
    }
    Path::new(file)
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
}

fn page(folder: &Folder, root: &Path, file: &Path, body: String) -> Page {
    let rel = relative(file, root);
    let area = rel
        .rsplit_once('/')
        .map_or("", |(area, _)| area)
        .to_string();
    let stem = &rel[..rel.len() - ".md".len()];
    Page {
        id: format!("{}:{stem}", folder.name),
        project: folder.name.clone(),
        kind: area_type(&area),
        title: title(&body, &text(file)),
        file: text(file),
        path: rel,
        area,
        body,
    }
}

fn read_pages(folder: &Folder) -> Vec<Page> {
    let root = docs_root(folder);
    markdown_under(&root, Path::new(&folder.path), MAX_PAGES)
        .iter()
        .filter_map(|file| Some(page(folder, &root, file, read(file)?)))
        .collect()
}

/// Each added folder with its number of pages and whether it has gone.
pub fn summaries() -> Vec<(Folder, usize, bool)> {
    list()
        .into_iter()
        .map(|folder| {
            let pages = page_files(&folder).len();
            let missing = !Path::new(&folder.path).is_dir();
            (folder, pages, missing)
        })
        .collect()
}

pub fn pages(name: &str) -> Result<(Folder, Vec<Page>), String> {
    let folder = get(name).ok_or_else(|| format!("no folder named '{name}'"))?;
    let pages = read_pages(&folder);
    Ok((folder, pages))
}

/// A file below the docs root, if it is inside the folder and outside any hidden or skipped one.
fn resolve(folder: &Folder, root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.contains('\0') || Path::new(rel).is_absolute() {
        return None;
    }
    let file = normalize(&root.join(rel));
    let base = PathBuf::from(&folder.path);
    let allowed = |candidate: &Path, base: &Path| {
        candidate.strip_prefix(base).is_ok_and(|inner| {
            !inner
                .components()
                .any(|part| skipped(&part.as_os_str().to_string_lossy()))
        })
    };
    (file.is_file() && allowed(&file, &base) && allowed(&real(&file), &real(&base))).then_some(file)
}

/// One page, if it is a readable markdown file inside the folder and not hidden or skipped.
pub fn get_page(name: &str, rel: &str) -> Result<Page, String> {
    let folder = get(name).ok_or_else(|| format!("no folder named '{name}'"))?;
    let rel = match rel.to_lowercase().ends_with(".md") {
        true => rel.to_string(),
        false => format!("{rel}.md"),
    };
    let none = || format!("no page '{rel}' in '{name}'");
    let root = docs_root(&folder);
    let file = resolve(&folder, &root, &rel).ok_or_else(none)?;
    let body = read(&file).ok_or_else(none)?;
    Ok(page(&folder, &root, &file, body))
}

const MEDIA: [&str; 10] = [
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".mp4", ".webm", ".mov",
];

/// (the folder, the file in it) behind an image or video a page refers to.
pub fn media(name: &str, rel: &str) -> Option<(PathBuf, PathBuf)> {
    let folder = get(name)?;
    let lower = rel.to_lowercase();
    if !MEDIA.iter().any(|extension| lower.ends_with(extension)) {
        return None;
    }
    let file = resolve(&folder, &docs_root(&folder), rel)?;
    let base = PathBuf::from(&folder.path);
    let inner = file.strip_prefix(&base).ok()?.to_path_buf();
    Some((base, inner))
}

/// Editors that open their own window, so one started with no terminal can be seen.
const WINDOWED: [&str; 12] = [
    "code",
    "code-insiders",
    "codium",
    "cursor",
    "windsurf",
    "zed",
    "subl",
    "mate",
    "bbedit",
    "gedit",
    "kate",
    "idea",
];

/// Open a page's file on this machine, in a windowed editor or the system's default.
/// Returns (the file, what opened it).
pub fn open_page(name: &str, rel: &str) -> Result<(String, String), String> {
    let page = get_page(name, rel)?;
    let editor = editor::command().and_then(|parts| {
        let program = Path::new(&parts[0])
            .file_name()?
            .to_string_lossy()
            .into_owned();
        WINDOWED
            .contains(&program.as_str())
            .then(|| editor::find(&program))?
    });
    let (program, before): (PathBuf, &[&str]) = match editor {
        Some(program) => (program, &[]),
        None if cfg!(target_os = "macos") => ("open".into(), &["-t"]),
        None => match editor::find("xdg-open") {
            Some(program) => (program, &[]),
            None => return Err(format!("nothing here can open files: {}", page.file)),
        },
    };
    let mut command = Command::new(&program);
    command
        .args(before)
        .arg(&page.file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // so that it outlives kb web
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .spawn()
        .map_err(|error| format!("couldn't open {}: {error}", page.file))?;
    std::thread::spawn(move || child.wait());
    let with = program
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok((page.file, with))
}

// --------------------------------------------------------------------------- scan

pub struct Project {
    pub name: String,
    pub path: String,
    pub pages: usize,
    pub types: Vec<&'static str>,
    pub added: bool,
}

pub struct Scan {
    pub directory: String,
    pub found: Vec<Project>,
    pub ignored: Vec<String>,
}

/// Projects under `directory` that have markdown in a docs/ folder.
pub fn scan(directory: &str, depth: usize) -> Result<Scan, String> {
    let base = resolve_path(directory);
    if !base.is_dir() {
        return Err(format!("not a directory: {}", base.display()));
    }
    let added = list();
    let ignore = ignored();
    let (mut found, mut left_out, mut pending) = (Vec::new(), Vec::new(), vec![(base.clone(), 0)]);
    while let Some((dir, level)) = pending.pop() {
        let path = text(&dir);
        if ignore.contains(&path) {
            left_out.push(path);
            continue;
        }
        let docs = dir.join("docs");
        if docs.is_dir() {
            let pages = markdown_under(&docs, &dir, MAX_PAGES);
            if !pages.is_empty() {
                let areas: Vec<_> = pages
                    .iter()
                    .filter_map(|page| area_type(&relative(page, &docs)))
                    .collect();
                let listed = added.iter().find(|f| f.path == path);
                found.push(Project {
                    name: listed.map_or_else(|| default_name(&path), |f| f.name.clone()),
                    pages: pages.len(),
                    types: CORE_TYPES
                        .into_iter()
                        .filter(|kind| areas.contains(kind))
                        .collect(),
                    added: listed.is_some(),
                    path,
                });
                continue; // a project's own subfolders belong to it
            }
        }
        if level < depth {
            let (dirs, _) = listing(&dir);
            pending.extend(
                dirs.iter()
                    .rev()
                    .filter(|d| !skipped(d))
                    .map(|d| (dir.join(d), level + 1)),
            );
        }
    }
    Ok(Scan {
        directory: text(&base),
        found,
        ignored: left_out,
    })
}

// --------------------------------------------------------------------------- search

/// Keyword matches across the added folders, best first. An unusable query matches nothing.
pub fn search(query: &str, project: Option<&str>, kind: Option<&str>) -> Vec<Page> {
    let pages: Vec<Page> = list()
        .iter()
        .filter(|folder| project.is_none_or(|name| folder.name == name))
        .flat_map(read_pages)
        .filter(|page| kind.is_none_or(|kind| page.kind == Some(kind)))
        .collect();
    if pages.is_empty() {
        return pages;
    }
    let ranked = rank(&pages, query).unwrap_or_default();
    let mut pages: Vec<Option<Page>> = pages.into_iter().map(Some).collect();
    ranked
        .into_iter()
        .filter_map(|n| pages.get_mut(usize::try_from(n).ok()?)?.take())
        .collect()
}

fn rank(pages: &[Page], query: &str) -> rusqlite::Result<Vec<i64>> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE VIRTUAL TABLE pages USING fts5(title, path, body)")?;
    let mut insert =
        db.prepare("INSERT INTO pages (rowid, title, path, body) VALUES (?, ?, ?, ?)")?;
    for (n, page) in pages.iter().enumerate() {
        insert.execute(params![n as i64, page.title, page.path, page.body])?;
    }
    let mut ranked = db.prepare(
        "SELECT rowid FROM pages WHERE pages MATCH ? ORDER BY bm25(pages, 10.0, 4.0, 1.0) LIMIT 50",
    )?;
    search::with_literal_fallback(query, |expression| {
        ranked.query_map([expression], |row| row.get(0))?.collect()
    })
}

pub fn interleave<T>(first: Vec<T>, second: Vec<T>) -> Vec<T> {
    let (mut first, mut second) = (first.into_iter(), second.into_iter());
    let mut out = Vec::new();
    loop {
        let (a, b) = (first.next(), second.next());
        if a.is_none() && b.is_none() {
            return out;
        }
        out.extend(a);
        out.extend(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_folders() {
        assert_eq!(default_name("/code/My App"), "my-app");
        assert_eq!(default_name("/code/shop/docs"), "shop");
        assert_eq!(default_name("/srv/www.example.com"), "example.com");
        assert_eq!(default_name("/code/..."), "folder");
    }

    #[test]
    fn areas() {
        assert_eq!(area_type("How-Tos/x.md"), Some("how-to"));
        assert_eq!(area_type("notes/x.md"), None);
        assert_eq!(area_type("reference.md"), None);
    }

    #[test]
    fn titles() {
        assert_eq!(
            title("```\n# no\n```\n#  Use `kb` [here](u) #\n", "/a/b.md"),
            "Use kb here"
        );
        assert_eq!(title("## second level\n", "/a/b.md"), "b");
    }

    #[test]
    fn takes_turns() {
        assert_eq!(interleave(vec![1, 2, 3], vec![10]), [1, 10, 2, 3]);
    }
}
