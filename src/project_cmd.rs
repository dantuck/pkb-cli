//! `kb project`, `kb docs` and `kb agents` on the command line.
use serde_json::{json, Value};

use crate::{agentfiles, projdocs, report, specs, Args};

/// The flags and switches these commands take.
pub const FLAGS: &[&str] = &["--dir", "--limit", "--link", "--hook", "--guard"];

fn or(lines: Vec<String>, empty: &str) -> String {
    if lines.is_empty() {
        empty.into()
    } else {
        lines.join("\n")
    }
}

/// None if `words` is not an action this binary knows.
pub fn run(command: &str, args: &Args) -> Option<Result<(), String>> {
    let limit = match args.flag("--limit") {
        Some(limit) => limit.parse().ok()?,
        None => 10,
    };
    let root = specs::project_root(args.flag("--dir"));
    let switch = |name| args.switches.contains(&name);
    let emit = |value: Value, text: String| crate::emit(args, value, || text);
    let done = match (command, args.words.as_slice()) {
        ("project", ["init"]) => projdocs::init(&root).map(|created| {
            let text = or(
                created.iter().map(|p| format!("created {p}")).collect(),
                "docs tree already in place",
            );
            emit(
                json!({"root": root.to_string_lossy(), "created": created}),
                text,
            );
        }),
        ("project", ["status"]) => projdocs::status(&root).map(|status| {
            let mut lines = vec![format!("project: {}", root.display())];
            for (folder, count) in &status.quadrants {
                let count = count.map_or("missing".into(), |n| format!("{n} page(s)"));
                lines.push(format!("  docs/{folder}: {count}"));
            }
            let specs: Vec<String> = status
                .specs
                .iter()
                .map(|(s, n)| format!("{n} {s}"))
                .collect();
            let specs = if specs.is_empty() {
                "none".into()
            } else {
                specs.join(", ")
            };
            lines.push(format!("  specs: {specs}"));
            lines.push(format!("  decisions: {}", status.decisions));
            lines.extend(
                status
                    .agents
                    .findings
                    .iter()
                    .map(|f| format!("  ! {} -> {}", f.issue, f.fix)),
            );
            lines.extend(status.duplicates.iter().map(|(kind, id, paths)| {
                format!(
                    "  ! duplicate {kind} id {id}: {} -> kb {kind} renumber <slug>",
                    paths.join(", ")
                )
            }));
            emit(status.json(&root), lines.join("\n"));
        }),
        ("docs", ["new", kind, title]) if projdocs::is_type(kind) => {
            projdocs::new_page(&root, kind, title).map(|value| {
                let path = value["path"].as_str().unwrap_or_default().to_string();
                emit(value, path);
            })
        }
        ("docs", ["check"]) => {
            let problems = projdocs::check(&root);
            if args.json {
                println!(
                    "{}",
                    Value::Array(problems.iter().map(projdocs::Problem::json).collect())
                );
            } else {
                let todo: Vec<report::Todo> =
                    problems.iter().map(projdocs::Problem::todo).collect();
                report::print("kb docs check", &todo);
            }
            Ok(())
        }
        ("docs", ["search", words @ ..]) if !words.is_empty() => {
            let hits = projdocs::search(&root, &words.join(" "), limit);
            let lines = hits
                .iter()
                .map(|h| format!("{}:{}  {}\n    {}", h.path, h.line, h.title, h.snippet));
            let text = or(lines.collect(), "no matches");
            emit(
                Value::Array(hits.iter().map(projdocs::Hit::json).collect()),
                text,
            );
            Ok(())
        }
        ("agents", ["init"]) => {
            let done =
                agentfiles::init(&root, switch("--link"), switch("--hook"), switch("--guard"));
            done.map(|actions| {
                let text = or(actions.clone(), "already up to date");
                emit(
                    json!({"root": root.to_string_lossy(), "actions": actions}),
                    text,
                );
            })
        }
        ("agents", ["check"]) => agentfiles::check(&root).map(|check| {
            if args.json {
                println!("{}", check.json());
            } else {
                let todo: Vec<report::Todo> = check
                    .findings
                    .iter()
                    .map(|f| report::Todo {
                        summary: f.issue.into(),
                        fix: Some(f.fix.into()),
                    })
                    .collect();
                report::print("kb agents check", &todo);
            }
        }),
        _ => return None,
    };
    Some(done)
}
