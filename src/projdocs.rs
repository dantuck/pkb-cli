//! A code project's Diataxis pages: plain markdown under docs/.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::{agentfiles, folders, new, repo, report, specs};

/// (type, folder, skeleton)
const QUADRANTS: [(&str, &str, &str); 4] = [
    (
        r##"tutorial"##,
        r##"tutorials"##,
        r##"# {title}

In this tutorial you will ...

## Before you start

## Step 1

## What you learned
"##,
    ),
    (
        r##"how-to"##,
        r##"how-to"##,
        r##"# {title}

Use this guide to ...

## Prerequisites

## Steps

1. 

## Troubleshooting
"##,
    ),
    (
        r##"reference"##,
        r##"reference"##,
        r##"# {title}

Facts to look up. Describe, do not instruct or argue.

## Overview
"##,
    ),
    (
        r##"explanation"##,
        r##"explanation"##,
        r##"# {title}

## Context

## Why it is this way

## Trade-offs
"##,
    ),
];

const SPECS_README: &str = r##"# Specs

One file per change, written before the code. Lifecycle: draft, approved, implementing, done. Manage with `kb spec`; start a session with `kb spec resume`.
"##;
const DECISIONS_README: &str = r##"# Decisions

Architecture decision records: one file per significant choice, kept after it is made. Manage with `kb adr`.
"##;
const DOCS_README: &str = "# Documentation\n\nOrganised by [Diataxis](https://diataxis.fr/):\n\n\
- [tutorials/](tutorials/): learning-oriented lessons\n\
- [how-to/](how-to/): goal-oriented task guides\n\
- [reference/](reference/): facts to look up\n\
- [explanation/](explanation/): background and rationale\n\
- [specs/](specs/): what we are building next, and its progress\n\
- [decisions/](decisions/): why we chose what we chose\n";

pub fn is_type(kind: &str) -> bool {
    QUADRANTS.iter().any(|(name, _, _)| *name == kind)
}

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The markdown files under docs/, a folder's own before its subfolders'.
fn pages(root: &Path) -> Vec<PathBuf> {
    let (mut found, mut pending) = (Vec::new(), vec![root.join("docs")]);
    while let Some(dir) = pending.pop() {
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => dirs.push(entry.path()),
                _ if entry.file_name().to_string_lossy().ends_with(".md") => {
                    files.push(entry.path())
                }
                _ => {}
            }
        }
        // folders stay in the order the filesystem lists them, as in Python's os.walk
        files.sort();
        found.extend(files);
        pending.extend(dirs.into_iter().rev());
    }
    found
}

fn read(path: &Path) -> String {
    repo::read_text(path).unwrap_or_default()
}

pub fn new_page(root: &Path, kind: &str, title: &str) -> Result<Value, String> {
    let title = title.trim();
    let Some((kind, folder, skeleton)) = QUADRANTS.iter().find(|(name, _, _)| *name == kind) else {
        return Err("unknown type".into());
    };
    if title.is_empty() {
        return Err("title is empty".into());
    }
    let dir = root.join("docs").join(folder);
    let path = dir.join(format!("{}.md", new::slugify(title)));
    std::fs::create_dir_all(&dir).map_err(io)?;
    match std::fs::File::create_new(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!("{} already exists", relative(root, &path)));
        }
        Err(error) => return Err(io(error)),
    }
    std::fs::write(&path, skeleton.replace("{title}", title)).map_err(io)?;
    Ok(json!({"type": kind, "title": title, "path": relative(root, &path)}))
}

/// {id: paths} for ids used by more than one document.
fn duplicate_ids(root: &Path, docs: &[specs::Doc]) -> Vec<(String, Vec<String>)> {
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    for doc in docs {
        let path = relative(root, doc.path());
        match seen.iter_mut().find(|(id, _)| *id == doc.id) {
            Some((_, paths)) => paths.push(path),
            None => seen.push((doc.id.clone(), vec![path])),
        }
    }
    seen.retain(|(_, paths)| paths.len() > 1);
    seen
}

pub struct Problem {
    pub path: String,
    pub issue: String,
    /// for the printed report, when the issue carries its own command
    summary: Option<(String, String)>,
}

impl Problem {
    fn new(path: String, issue: String) -> Self {
        Problem {
            path,
            issue,
            summary: None,
        }
    }

    pub fn json(&self) -> Value {
        json!({"path": self.path, "issue": self.issue})
    }

    pub fn todo(&self) -> report::Todo {
        match &self.summary {
            Some((summary, fix)) => report::Todo {
                summary: format!("{}: {summary}", self.path),
                fix: Some(fix.clone()),
            },
            None => report::Todo {
                summary: format!("{}: {}", self.path, self.issue),
                fix: None,
            },
        }
    }
}

/// Structural problems in docs/. Heuristic, so advice rather than errors.
pub fn check(root: &Path) -> Vec<Problem> {
    let base = root.join("docs");
    if !base.is_dir() {
        let mut problem = Problem::new(
            "docs".into(),
            "no docs/ directory (run `kb project init`)".into(),
        );
        problem.summary = Some(("no docs/ directory".into(), "kb project init".into()));
        return vec![problem];
    }
    let mut found: Vec<Problem> = QUADRANTS
        .iter()
        .filter(|(_, folder, _)| !base.join(folder).is_dir())
        .map(|(_, folder, _)| {
            let path = Path::new("docs")
                .join(folder)
                .to_string_lossy()
                .into_owned();
            Problem::new(path, "missing Diataxis directory".into())
        })
        .collect();
    let texts: Vec<(PathBuf, String)> = pages(root)
        .into_iter()
        .map(|path| (path.clone(), read(&path)))
        .collect();
    let indexes: String = texts
        .iter()
        .filter(|(p, _)| name(p) == "README.md")
        .map(|(_, t)| t.as_str())
        .collect();
    let steps = pattern(r"(?m)^\s*\d+\.\s+\S");
    let links = pattern(r"\]\(([^)\s]+)\)");
    let scheme = pattern(r"^(\w+:|#)");
    let numbered = pattern(r"^\d{4}-");
    for (path, text) in &texts {
        let dir = path.parent().unwrap_or(&base);
        let parent = relative(&base, dir);
        let file = name(path);
        let quadrant = QUADRANTS.iter().any(|(_, folder, _)| *folder == parent);
        let mut add = |issue: String| found.push(Problem::new(relative(root, path), issue));
        if parent.is_empty() && file != "README.md" {
            add("not filed under a Diataxis quadrant".into());
        }
        if matches!(parent.as_str(), "explanation" | "reference")
            && steps.find_iter(text).count() >= 5
        {
            add(format!("numbered steps in {parent}/: looks like a how-to"));
        }
        if quadrant && file != "README.md" && !indexes.contains(&file) {
            add("not linked from any README index".into());
        }
        if matches!(parent.as_str(), "specs" | "decisions")
            && file != "README.md"
            && !numbered.is_match(&file)
        {
            add("no NNNN- prefix, so kb spec/adr cannot see it".into());
        }
        for link in links.captures_iter(text) {
            let target = &link[1];
            let file_part = target.split('#').next().unwrap_or_default();
            if !file_part.is_empty()
                && !scheme.is_match(target)
                && !folders::normalize(&dir.join(file_part)).exists()
            {
                add(format!("broken link: {target}"));
            }
        }
    }
    for kind in [&specs::SPEC, &specs::ADR] {
        for (id, paths) in duplicate_ids(root, &specs::all(root, kind)) {
            let summary = format!(
                "duplicate {} id {id} (also {})",
                kind.name,
                paths[1..].join(", ")
            );
            let fix = format!("kb {} renumber <slug>", kind.name);
            let mut problem = Problem::new(paths[0].clone(), format!("{summary}; run `{fix}`"));
            problem.summary = Some((summary, fix));
            found.push(problem);
        }
    }
    found
}

pub struct Hit {
    pub path: String,
    pub title: String,
    pub score: usize,
    pub line: usize,
    pub snippet: String,
}

impl Hit {
    pub fn json(&self) -> Value {
        json!({"path": self.path, "title": self.title, "score": self.score, "line": self.line,
               "snippet": self.snippet})
    }
}

/// Pages holding every term, ignoring case, best first.
pub fn search(root: &Path, query: &str, limit: usize) -> Vec<Hit> {
    let lowered = query.to_lowercase();
    let terms: Vec<&str> = lowered.split_whitespace().collect();
    let Some(first) = terms.first() else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for path in pages(root) {
        let text = read(&path);
        let low = text.to_lowercase();
        if !terms.iter().all(|term| low.contains(term)) {
            continue;
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let heading = lines.iter().find(|line| line.starts_with("# "));
        let title = heading.map_or_else(
            || name(&path),
            |l| l.trim_start_matches(['#', ' ']).trim().to_string(),
        );
        let title_low = title.to_lowercase();
        let line = lines
            .iter()
            .position(|line| line.to_lowercase().contains(first))
            .map_or(1, |n| n + 1);
        let score = terms
            .iter()
            .map(|term| low.matches(term).count())
            .sum::<usize>()
            + 5 * terms
                .iter()
                .filter(|term| title_low.contains(**term))
                .count();
        let snippet = lines[line - 1].trim().chars().take(160).collect();
        hits.push(Hit {
            path: relative(root, &path),
            title,
            score,
            line,
            snippet,
        });
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
    hits.truncate(limit);
    hits
}

/// Create the docs tree. Never overwrites. The files made.
pub fn init(root: &Path) -> Result<Vec<String>, String> {
    let mut files: Vec<(String, &str)> = QUADRANTS
        .iter()
        .map(|(_, folder, _)| (format!("docs/{folder}/.gitkeep"), ""))
        .collect();
    files.push(("docs/specs/README.md".into(), SPECS_README));
    files.push(("docs/decisions/README.md".into(), DECISIONS_README));
    files.push(("docs/README.md".into(), DOCS_README));
    let mut created = Vec::new();
    for (file, content) in files {
        let path = root.join(&file);
        if path.exists() {
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap_or(root)).map_err(io)?;
        std::fs::write(&path, content).map_err(io)?;
        created.push(file);
    }
    Ok(created)
}

pub struct Status {
    /// (folder, pages in it, or None if it is missing)
    pub quadrants: Vec<(&'static str, Option<usize>)>,
    /// (status, specs with it)
    pub specs: Vec<(String, usize)>,
    pub decisions: usize,
    pub agents: agentfiles::Check,
    /// (kind, id, paths)
    pub duplicates: Vec<(&'static str, String, Vec<String>)>,
}

impl Status {
    pub fn json(&self, root: &Path) -> Value {
        let quadrants: Map<String, Value> = self
            .quadrants
            .iter()
            .map(|(folder, count)| (folder.to_string(), json!(count)))
            .collect();
        let by_status: Map<String, Value> = self
            .specs
            .iter()
            .map(|(status, count)| (status.clone(), json!(count)))
            .collect();
        let mut duplicates: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
        for (kind, id, paths) in &self.duplicates {
            duplicates
                .entry(kind)
                .or_default()
                .insert(id.clone(), json!(paths));
        }
        json!({"root": root.to_string_lossy(), "quadrants": quadrants, "specs": by_status,
               "decisions": self.decisions, "agents": self.agents.json(), "duplicate_ids": duplicates})
    }
}

pub fn status(root: &Path) -> Result<Status, String> {
    let quadrants = QUADRANTS
        .iter()
        .map(|(_, folder, _)| {
            let count = std::fs::read_dir(root.join("docs").join(folder))
                .ok()
                .map(|entries| {
                    entries
                        .flatten()
                        .filter(|e| e.file_name().to_string_lossy().ends_with(".md"))
                        .count()
                });
            (*folder, count)
        })
        .collect();
    let (found, decisions) = (
        specs::all(root, &specs::SPEC),
        specs::all(root, &specs::ADR),
    );
    let mut by_status: Vec<(String, usize)> = Vec::new();
    for doc in &found {
        match by_status
            .iter_mut()
            .find(|(status, _)| *status == doc.status)
        {
            Some((_, count)) => *count += 1,
            None => by_status.push((doc.status.clone(), 1)),
        }
    }
    let duplicates = [(&specs::SPEC, &found), (&specs::ADR, &decisions)]
        .into_iter()
        .flat_map(|(kind, docs)| {
            duplicate_ids(root, docs)
                .into_iter()
                .map(|(id, paths)| (kind.name, id, paths))
        })
        .collect();
    let agents = agentfiles::check(root)?;
    Ok(Status {
        quadrants,
        specs: by_status,
        decisions: decisions.len(),
        agents,
        duplicates,
    })
}
