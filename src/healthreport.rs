//! `kb health`: whether kb is set up right (as `kb doctor`) and whether its background jobs have
//! been working. It only reads, and stays off the network.
use std::path::Path;
use std::process::ExitCode;

use chrono::{DateTime, Local};
use serde_json::{json, Value};

use crate::{health, runlog, service};

/// A failed run's message, and how often and when it was seen.
struct Seen {
    job: String,
    message: String,
    count: usize,
    first: String,
    last: String,
}

fn jobs_and_errors(root: &Path) -> (Vec<Value>, Vec<Seen>) {
    let now = Local::now().fixed_offset();
    let (mut jobs, mut errors): (Vec<Value>, Vec<Seen>) = Default::default();
    for job in runlog::jobs(root) {
        let record = runlog::load(root, &job);
        let runs = runlog::recent(&record, now);
        let Some(latest) = runs.last() else {
            continue;
        };
        let failures = runs
            .iter()
            .rev()
            .take_while(|run| run["ok"] != true)
            .count();
        for run in &runs {
            let time = run["time"].as_str().unwrap_or_default();
            for message in run["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let known = errors
                    .iter()
                    .position(|e| e.job == job && e.message == message);
                let at = known.unwrap_or_else(|| {
                    let (job, message) = (job.clone(), message.to_string());
                    errors.push(Seen {
                        job,
                        message,
                        count: 0,
                        first: time.into(),
                        last: time.into(),
                    });
                    errors.len() - 1
                });
                errors[at].count += 1;
                errors[at].last = time.into();
            }
        }
        // kb web only records what went wrong, so it has no runs to count
        let failures = (job != "web").then_some(failures);
        jobs.push(
            json!({"job": job, "last_run": latest["time"], "ok": latest["ok"] == true,
                         "last_success": record["last_success"], "failures_in_a_row": failures}),
        );
    }
    let time = |seen: &Seen| DateTime::parse_from_rfc3339(&seen.last).ok();
    errors.sort_by_key(|seen| std::cmp::Reverse(time(seen)));
    (jobs, errors)
}

pub fn run(root: &Path, as_json: bool) -> ExitCode {
    let (jobs, errors) = jobs_and_errors(root);
    let (ok, todo) = health::checks(Some(root), false);
    let todo: Vec<String> = todo
        .iter()
        .filter(|t| !t.optional)
        .map(|t| runlog::redact(&t.line()))
        .collect();
    if as_json {
        let errors: Vec<Value> = errors
            .iter()
            .map(|e| json!({"job": e.job, "message": e.message, "count": e.count, "first": e.first, "last": e.last}))
            .collect();
        let ok: Vec<String> = ok.iter().map(|line| runlog::redact(line)).collect();
        println!(
            "{}",
            json!({"version": env!("CARGO_PKG_VERSION"), "services": service::info(), "jobs": jobs, "errors": errors,
                   "doctor": {"ok": ok, "todo": todo}})
        );
        return ExitCode::SUCCESS;
    }
    for job in &jobs {
        let text = |key: &str| job[key].as_str().unwrap_or("never").to_string();
        // only errors are recorded: there are no runs to judge
        if job["failures_in_a_row"].is_null() && job["ok"] != true {
            println!(
                "{:<14} {:<8} last error {}",
                text("job"),
                "errors",
                text("last_run")
            );
            continue;
        }
        let state = if job["ok"] == true { "ok" } else { "failing" };
        println!(
            "{:<14} {state:<8} last run {}, last success {}",
            text("job"),
            text("last_run"),
            text("last_success")
        );
    }
    if jobs.is_empty() {
        println!("no background runs recorded in the last 7 days");
    }
    for e in &errors {
        println!(
            "\n{}: {}\n  {}x, {} to {}",
            e.job, e.message, e.count, e.first, e.last
        );
    }
    for line in todo {
        println!("\n[todo] {line}");
    }
    ExitCode::SUCCESS
}
