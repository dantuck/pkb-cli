//! What the background jobs did lately: .pkb/health/<job>.json, with secrets taken out.
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeDelta};
use regex::Regex;
use serde_json::{json, Value};

const MAX_ERRORS: usize = 5;
const MAX_LENGTH: usize = 300;

/// `text` without passwords, tokens or query strings.
fn redact(text: &str) -> String {
    let rules = [
        (r#"(?i)(\b[a-z][a-z0-9+.-]*://)[^/\s'"]*@"#, "$1"),
        (
            r#"(?i)(\b[a-z][a-z0-9+.-]*://[^\s?#'"<>]*)[?#][^\s'"<>]*"#,
            "$1",
        ),
        (
            r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]+",
            "$1 [redacted]",
        ),
        (
            r"(?i)\b([\w-]*(?:token|secret|password|api_?key)[\w-]*\s*[=:]\s*)[^\s,;]+",
            "${1}[redacted]",
        ),
        (
            r"\b(?:gh[pousr]_|github_pat_|glpat-|eyJ)[A-Za-z0-9._-]{8,}",
            "[redacted]",
        ),
    ];
    rules
        .iter()
        .fold(text.to_string(), |text, (pattern, replacement)| {
            Regex::new(pattern)
                .expect("a valid pattern")
                .replace_all(&text, *replacement)
                .into_owned()
        })
}

/// The messages worth keeping from a failed run's output.
pub fn error_lines(output: &str) -> Vec<String> {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let found: Vec<String> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("error:"))
        .map(|m| m.trim().to_string())
        .collect();
    match found.is_empty() {
        // a crash has no "error:" line; its last line says what happened
        true => lines
            .last()
            .map(|line| line.to_string())
            .into_iter()
            .collect(),
        false => found,
    }
}

fn path(root: &Path, job: &str) -> PathBuf {
    root.join(".pkb/health").join(format!("{job}.json"))
}

/// Drop a job that is no longer in use, so its old failures do not linger.
pub fn forget(root: &Path, job: &str) {
    let _ = std::fs::remove_file(path(root, job));
}

/// Never fails: it must not turn a job that worked into one that failed.
pub fn record(root: &Path, job: &str, ok: bool, errors: &[String]) {
    let now = Local::now().fixed_offset();
    let stamp = now.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
    let path = path(root, job);
    let old: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let recent = |run: &&Value| {
        let time = run["time"]
            .as_str()
            .and_then(|time| DateTime::parse_from_rfc3339(time).ok());
        time.is_some_and(|time| time >= now - TimeDelta::days(7))
    };
    let mut runs: Vec<Value> = old["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(recent)
        .cloned()
        .collect();
    let errors: Vec<String> = errors
        .iter()
        .take(MAX_ERRORS)
        .map(|e| redact(e).chars().take(MAX_LENGTH).collect())
        .collect();
    runs.push(json!({"time": stamp, "ok": ok, "errors": errors}));
    let success = if ok {
        json!(stamp)
    } else {
        old["last_success"].clone()
    };
    let data = json!({"runs": runs, "last_success": success}).to_string();
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::create_dir_all(root.join(".pkb/health")).is_ok()
        && std::fs::write(&temp, data).is_ok()
    {
        let _ = std::fs::rename(&temp, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_secrets_out() {
        for (from, to) in [
            ("https://me:pw@host/p?key=1#f x", "https://host/p x"),
            (
                "Authorization: Bearer abc.def",
                "Authorization: Bearer [redacted]",
            ),
            ("MY_API_KEY=abc123, ok", "MY_API_KEY=[redacted], ok"),
            ("saw ghp_abcdefgh123", "saw [redacted]"),
        ] {
            assert_eq!(redact(from), to);
        }
    }
}
