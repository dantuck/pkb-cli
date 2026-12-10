//! Committing the data repo after a change.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use crate::repo;

/// Derived files the auto-commit must never pick up.
pub const EXCLUDES: [&str; 4] = [
    ".pkb/fts.db",
    "*.md.lock",
    ".pkb/entry-new.lock",
    ".pkb/health/",
];

/// Stage and commit whatever changed. Does nothing outside a git repo, and never fails.
pub fn autocommit(root: &Path, message: &str) {
    if !root.join(".git").is_dir() {
        return;
    }
    let Ok(_lock) = repo::lock(&root.join(".git/kb-autocommit.lock")) else {
        return;
    };
    exclude(root);
    let dirty = run(root, &["status", "--porcelain"])
        .is_some_and(|out| out.status.success() && !out.stdout.is_empty());
    if !dirty {
        return;
    }
    run(root, &["add", "-A"]);
    let committed =
        run(root, &["commit", "--quiet", "-m", message]).is_some_and(|out| out.status.success());
    if committed && auto_push(root) {
        let upstream = ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"];
        if run(root, &upstream).is_some_and(|out| out.status.success()) {
            run(root, &["push"]); // best effort: a failed push must not fail the write
        }
    }
}

pub struct Upstream {
    pub name: String,
    pub ahead: usize,
    pub behind: usize,
}

fn stdout(root: &Path, args: &[&str]) -> Option<String> {
    let output = run(root, args).filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The upstream of the repo's branch and how far apart they are, as of the last fetch.
pub fn upstream(root: &Path) -> Option<Upstream> {
    let name = stdout(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )?;
    let counts = stdout(
        root,
        &[
            "rev-list",
            "--left-right",
            "--count",
            &format!("{name}...HEAD"),
        ],
    );
    let counts = counts.unwrap_or_default();
    let mut numbers = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
    let (behind, ahead) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    Some(Upstream {
        name,
        ahead,
        behind,
    })
}

/// `git push`, or why it did not work.
pub fn push(root: &Path) -> Result<(), String> {
    if !root.join(".git").is_dir() {
        return Err("not a git repo".into());
    }
    if upstream(root).is_none() {
        return Err(
            "no upstream configured -- `git push -u <remote> <branch>` once to set one".into(),
        );
    }
    let output = run(root, &["push"]).ok_or("git push failed")?;
    if output.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if why.is_empty() {
        "git push failed".into()
    } else {
        why
    })
}

fn run(root: &Path, args: &[&str]) -> Option<Output> {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()
}

pub fn exclude(root: &Path) {
    let path = root.join(".git/info/exclude");
    if !root.join(".git/info").is_dir() {
        return;
    }
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    let missing: Vec<&str> = EXCLUDES
        .into_iter()
        .filter(|line| !text.contains(line))
        .collect();
    if missing.is_empty() {
        return;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&(missing.join("\n") + "\n"));
    let _ = fs::write(path, text);
}

/// `auto_push: true` at the top level of .pkb/config.yml.
fn auto_push(root: &Path) -> bool {
    let config = fs::read_to_string(root.join(".pkb/config.yml")).unwrap_or_default();
    config
        .lines()
        .filter_map(|line| line.strip_prefix("auto_push:"))
        .next_back()
        .is_some_and(|value| {
            value
                .trim()
                .trim_matches(['"', '\''])
                .eq_ignore_ascii_case("true")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;
    use std::process::Command;

    fn git(dir: &TestDir, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir.path(""))
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn commits_changes_but_not_derived_files() {
        let dir = TestDir::new();
        git(&dir, &["init", "--quiet"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "user.email", "t@example.invalid"]);
        dir.file("how-to/a.md", "x");
        dir.file("how-to/a.md.lock", "");
        dir.file(".pkb/fts.db", "x");
        autocommit(&dir.path(""), "add a");
        assert_eq!(git(&dir, &["log", "--format=%s"]), "add a\n");
        assert_eq!(git(&dir, &["status", "--porcelain"]), "");
        assert_eq!(git(&dir, &["ls-files"]), "how-to/a.md\n");
        autocommit(&dir.path(""), "nothing");
        assert_eq!(git(&dir, &["log", "--format=%s"]), "add a\n");
    }
}
