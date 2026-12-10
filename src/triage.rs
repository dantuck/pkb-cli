//! `kb triage`: how long the inbox's items have been waiting. It only reports.
use std::path::Path;
use std::process::ExitCode;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::{modify, repo, settings};

/// Exit 1 when something has waited longer than `inbox_triage_days`.
pub fn run(root: &Path, as_json: bool) -> ExitCode {
    let threshold = settings::load(root)["inbox_triage_days"]
        .as_i64()
        .unwrap_or(14);
    let now = Utc::now();
    // (days waiting, path, id, title)
    let mut rows: Vec<(i64, String, String, String)> = repo::markdown_files(root)
        .into_iter()
        .filter(|path| path.starts_with("inbox/"))
        .map(|path| {
            let file = root.join(&path);
            let fields = modify::read(&file).map(|(fields, _)| fields).ok();
            let text = |key: &str| {
                let value = fields.as_ref().and_then(|fields| fields.get(key));
                value
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let created = DateTime::parse_from_rfc3339(&text("created"))
                .map(|time| time.with_timezone(&Utc))
                .unwrap_or_else(|_| {
                    let changed = file.metadata().and_then(|meta| meta.modified());
                    changed.unwrap_or_else(|_| SystemTime::now()).into()
                });
            let age = now
                .signed_duration_since(created)
                .num_seconds()
                .div_euclid(86_400);
            let (id, title) = (text("id"), text("title"));
            (age, path, id, title)
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let overdue = rows.iter().filter(|row| row.0 > threshold).count();
    let failed = ExitCode::from(u8::from(overdue > 0));

    if as_json {
        let items: Vec<Value> = rows
            .iter()
            .map(|(age, path, id, title)| {
                json!({"path": path, "id": id, "title": title, "age_days": age, "overdue": *age > threshold})
            })
            .collect();
        println!("{}", json!({"threshold_days": threshold, "items": items}));
        return failed;
    }
    if rows.is_empty() {
        println!("triage: inbox is empty");
        return failed;
    }
    println!(
        "triage: {} item(s) in inbox, {overdue} overdue (> {threshold}d)\n",
        rows.len()
    );
    for (age, path, id, title) in &rows {
        let flag = if *age > threshold { "OVERDUE" } else { "ok" };
        let id = if id.is_empty() { "?" } else { id };
        let name = if title.is_empty() { path } else { title };
        println!("  [{flag:7}] {age:>4}d  {id:<18} {name}");
    }
    if overdue > 0 {
        println!(
            "\nrun `kb inbox` to promote/redirect/discard -- triage only reports, it doesn't act"
        );
    }
    failed
}
