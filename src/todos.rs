//! TODOs, kept by the `bd` (beads) command line tool.
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeDelta};
use regex::Regex;
use serde_json::{Map, Value};

use crate::config;

pub type Time = DateTime<FixedOffset>;

pub fn now() -> Time {
    Local::now().fixed_offset()
}

/// Run `bd` in the data repo: its trimmed stdout, or its trimmed stderr as the error.
pub fn bd(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("bd")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    match output.status.success() {
        true => Ok(text(&output.stdout)),
        false => Err(text(&output.stderr)),
    }
}

/// A timestamp as bd writes it; one without a zone is local time.
fn time(value: Option<&Value>) -> Option<Time> {
    let text = value?.as_str().filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text).ok().or_else(|| {
        let naive: NaiveDateTime = text.parse().ok()?;
        Some(naive.and_local_timezone(Local).earliest()?.fixed_offset())
    })
}

fn status(issue: &Value) -> &str {
    issue["status"].as_str().unwrap_or_default()
}

/// When a todo next comes due: its due date, or the end of a snooze that runs past it.
fn remind_at(issue: &Value) -> Option<Time> {
    if status(issue) == "closed" {
        return None;
    }
    let due = time(issue.get("due_at"));
    let until = time(issue.get("defer_until")).filter(|_| status(issue) == "deferred");
    due.into_iter().chain(until).max()
}

pub fn is_snoozed(issue: &Value, now: Time) -> bool {
    status(issue) == "deferred" && time(issue.get("defer_until")).is_none_or(|until| until > now)
}

/// Open (or all) issues by priority and, within one, soonest due first, undated last.
pub fn list(root: &Path, all: bool) -> Result<Vec<Value>, String> {
    let mut args = vec!["list", "--json", "--sort", "priority", "--limit", "0"];
    if all {
        args.push("--all");
    }
    let mut issues: Vec<Value> =
        serde_json::from_str(&bd(root, &args)?).map_err(|error| error.to_string())?;
    // the sort is stable, so ties keep bd's order
    issues.sort_by_key(|issue| {
        let due = remind_at(issue).map_or(i64::MAX, |when| when.timestamp_micros());
        (issue["priority"].as_i64().unwrap_or(2), due)
    });
    Ok(issues)
}

/// A "when" as bd should read it: bd takes a bare `m` as months, and wants `+` before `2h`.
fn resolve_when(text: &str, now: Time) -> String {
    let pattern = |pattern| Regex::new(pattern).expect("a valid pattern");
    let text = text.trim();
    if let Some(found) = pattern(r"(?i)^\+?(\d+)\s*(m|min|mins|minute|minutes)$").captures(text) {
        let then = found[1].parse().ok().and_then(TimeDelta::try_minutes);
        if let Some(then) = then.and_then(|minutes| now.checked_add_signed(minutes)) {
            return then.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
        }
    }
    match pattern(r"(?i)^(\d+)\s*([hdw])$").captures(text) {
        Some(found) => format!("+{}{}", &found[1], found[2].to_lowercase()),
        None => text.to_string(),
    }
}

/// "due in 2h", "overdue 3d", "snoozed 1d", or "" for a todo with neither date.
fn format_due(issue: &Value, now: Time) -> String {
    let Some(when) = remind_at(issue) else {
        return String::new();
    };
    let seconds = (when - now).num_seconds();
    let span = seconds.abs();
    let amount = [("d", 86_400), ("h", 3_600), ("m", 60)]
        .into_iter()
        .find(|(_, size)| span >= *size)
        .map_or("<1m".into(), |(unit, size)| {
            format!("{}{unit}", span / size)
        });
    match (is_snoozed(issue, now), seconds > 0) {
        (true, _) => format!("snoozed {amount}"),
        (false, true) => format!("due in {amount}"),
        (false, false) => format!("overdue {amount}"),
    }
}

/// The note after a listed todo about when it is due.
pub fn due_suffix(issue: &Value) -> String {
    match format_due(issue, now()) {
        label if label.is_empty() => label,
        label => format!("  ({label})"),
    }
}

/// Where `kb remind` records what it has announced; per machine, never committed.
fn reminded() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").filter(|base| !base.is_empty());
    let base = base.map_or_else(|| config::home().join(".local/state"), PathBuf::from);
    base.join("pkb-cli/reminded.json")
}

/// Re-arm one todo's reminder, for when its date changes.
fn forget(id: &str) {
    let path = reminded();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut state: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
    if state.shift_remove(id).is_some_and(|last| !last.is_null()) {
        if let Err(error) = std::fs::write(&path, Value::Object(state).to_string()) {
            eprintln!("warning: couldn't update {}: {error}", path.display());
        }
    }
}

/// Hide a todo until `until`, then remind again. Sets the due date too, so one without comes due.
pub fn snooze(root: &Path, id: &str, until: &str) -> Result<(), String> {
    let when = resolve_when(until, now());
    bd(root, &["defer", id, "--until", &when])?;
    bd(root, &["update", id, "--due", &when])?;
    forget(id);
    Ok(())
}

/// Set a todo's due date, or clear it with "".
pub fn set_due(root: &Path, id: &str, due: &str) -> Result<(), String> {
    let when = if due.is_empty() {
        String::new()
    } else {
        resolve_when(due, now())
    };
    // forgotten before bd runs, as kb does
    forget(id);
    bd(root, &["update", id, "--due", &when]).map(drop)
}

pub struct NewTodo<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub priority: &'a str,
    pub kind: &'a str,
    pub labels: Option<&'a str>,
    pub due: Option<&'a str>,
    pub json: bool,
}

/// bd's confirmation, or its issue JSON.
pub fn create(root: &Path, todo: &NewTodo) -> Result<String, String> {
    let mut args = vec![
        "create",
        "--title",
        todo.title,
        "--type",
        todo.kind,
        "--priority",
        todo.priority,
    ];
    let given = |value: Option<&str>| value.is_some_and(|value| !value.is_empty());
    if given(todo.description) {
        args.extend(["--description", todo.description.unwrap_or_default()]);
    }
    if given(todo.labels) {
        args.extend(["--labels", todo.labels.unwrap_or_default()]);
    }
    let due = todo
        .due
        .filter(|due| !due.is_empty())
        .map(|due| resolve_when(due, now()));
    if let Some(due) = &due {
        args.extend(["--due", due]);
    }
    if todo.json {
        args.push("--json");
    }
    bd(root, &args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(text: &str) -> Time {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    #[test]
    fn rewrites_what_bd_would_misread() {
        let now = at("2026-01-01T09:00:00+00:00");
        assert_eq!(resolve_when(" 30m ", now), "2026-01-01T09:30:00+00:00");
        assert_eq!(resolve_when("+5 Minutes", now), "2026-01-01T09:05:00+00:00");
        assert_eq!(resolve_when("2H", now), "+2h");
        for same in ["+2d", "tomorrow", "friday", "2026-11-02"] {
            assert_eq!(resolve_when(same, now), same);
        }
    }

    #[test]
    fn labels() {
        let now = at("2026-01-10T00:00:00+00:00");
        let due = |issue: Value| format_due(&issue, now);
        assert_eq!(due(json!({})), "");
        assert_eq!(due(json!({"due_at": "2026-01-07T00:00:00Z"})), "overdue 3d");
        assert_eq!(due(json!({"due_at": "2026-01-10T02:30:00Z"})), "due in 2h");
        assert_eq!(due(json!({"due_at": "2026-01-10T00:00:30Z"})), "due in <1m");
        assert_eq!(
            due(json!({"due_at": "2026-01-07T00:00:00Z", "status": "closed"})),
            ""
        );
        // a snooze that runs past the due date moves it
        let snoozed = json!({"status": "deferred", "due_at": "2026-01-07T00:00:00Z",
                             "defer_until": "2026-01-11T00:00:00Z"});
        assert_eq!(due(snoozed), "snoozed 1d");
    }
}
