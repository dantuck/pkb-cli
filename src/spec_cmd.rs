//! `kb spec` and `kb adr` on the command line.
use serde_json::Value;

use crate::{specs, Args};

/// The flags and switches both commands take.
pub const FLAGS: &[&str] = &[
    "--dir",
    "--tags",
    "--status",
    "--problem",
    "--all",
    "--by",
    "--force",
    "--expect-sha256",
    "--undo",
    "--quiet",
];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// One listed document.
fn line(doc: &Value) -> String {
    let tasks = match &doc["tasks"] {
        Value::Null => String::new(),
        tasks => format!("  [{}/{}]", tasks["done"], tasks["total"]),
    };
    format!(
        "{}  {:<12} {}{tasks}",
        text(doc, "id"),
        text(doc, "status"),
        text(doc, "title")
    )
}

fn lines(lines: Vec<String>, empty: String) -> String {
    if lines.is_empty() {
        empty
    } else {
        lines.join("\n")
    }
}

/// None if `words` is not an action this binary knows; else what to print and the JSON for it.
pub fn run(command: &str, args: &Args) -> Option<Result<(), String>> {
    let kind = if command == "spec" {
        &specs::SPEC
    } else {
        &specs::ADR
    };
    let spec = kind.name == "spec";
    let known = match args.words.as_slice() {
        ["new", _]
        | ["list"]
        | ["show", _]
        | ["status", _]
        | ["status", _, _]
        | ["renumber", _] => true,
        ["task", _, _] | ["todos", _] | ["resume"] => spec,
        _ => false,
    };
    known.then(|| action(kind, args))
}

fn action(kind: &specs::Kind, args: &Args) -> Result<(), String> {
    let root = specs::project_root(args.flag("--dir"));
    let switch = |name| args.switches.contains(&name);
    let (value, text): (Value, String) = match args.words.as_slice() {
        ["new", title] => {
            let (tags, problem) = (
                args.flag("--tags").unwrap_or_default(),
                args.flag("--problem"),
            );
            let value = specs::create(&root, kind, title, tags, problem.unwrap_or_default())?;
            let path = text(&value, "path").to_string();
            (value, path)
        }
        ["list"] if kind.name == "spec" && switch("--all") => {
            let value = specs::list_everywhere(args.flag("--status"));
            let items = |key: &str| value[key].as_array().cloned().unwrap_or_default();
            let mut out: Vec<String> = items("specs")
                .iter()
                .map(|s| format!("{:<20} {}", text(s, "project"), line(s)))
                .collect();
            out.extend(
                items("problems")
                    .iter()
                    .map(|p| format!("! {}: {}", text(p, "project"), text(p, "message"))),
            );
            let out = lines(
                out,
                "no specs in any added folder (see `kb folders`)".into(),
            );
            (value, out)
        }
        ["list"] => {
            let wanted = args.flag("--status").filter(|status| !status.is_empty());
            let mut docs = specs::all(&root, kind);
            docs.retain(|doc| wanted.is_none_or(|status| doc.status == status));
            let docs: Vec<Value> = docs.iter().map(|doc| specs::summary(&root, doc)).collect();
            let out = lines(
                docs.iter().map(line).collect(),
                format!("no {}s", kind.name),
            );
            (Value::Array(docs), out)
        }
        ["show", reference] => {
            let value = specs::show(&root, kind, reference)?;
            let content = text(&value, "content").to_string();
            (value, content)
        }
        ["status", reference] => {
            let value = specs::summary(&root, &specs::find(&root, kind, reference)?);
            let out = line(&value);
            (value, out)
        }
        ["status", reference, status] => {
            let change = specs::Change {
                status,
                by: args.flag("--by"),
                force: switch("--force"),
                expect: args.flag("--expect-sha256"),
            };
            let value = specs::set_status(&root, kind, reference, &change)?;
            let out = format!(
                "{}: {} -> {}",
                text(&value, "id"),
                text(&value, "previous"),
                text(&value, "status")
            );
            (value, out)
        }
        ["task", reference, task] => {
            let value = specs::set_task(&root, reference, task, switch("--undo"))?;
            let mark = if value["done"] == true { "[x]" } else { "[ ]" };
            let progress = &value["progress"];
            let out = format!(
                "{mark} {}: {}  ({}/{})",
                text(&value, "task"),
                text(&value, "text"),
                progress["done"],
                progress["total"]
            );
            (value, out)
        }
        ["todos", reference] => {
            let value = specs::make_todos(&root, reference).map_err(|failed| failed.message)?;
            let created = value["created"].as_array().cloned().unwrap_or_default();
            let out = created
                .iter()
                .map(|c| format!("{} -> bd {}", text(c, "task"), text(c, "bd")))
                .collect();
            let out = lines(out, "every open task already has a bd issue".into());
            (value, out)
        }
        ["renumber", reference] => {
            let value = specs::renumber(&root, kind, reference)?;
            let (old, id) = (text(&value, "previous"), text(&value, "id"));
            let out = format!(
                "{old} -> {id}: {} (update any references to {old})",
                text(&value, "path")
            );
            (value, out)
        }
        _ => {
            let active = specs::resume(&root);
            if switch("--quiet") && active.is_empty() {
                return Ok(()); // a session hook: nothing to add when there is nothing to resume
            }
            let blocks: Vec<String> = active
                .iter()
                .map(|s| {
                    let next = match &s["next_task"] {
                        Value::Null => "(no open tasks)".into(),
                        next => format!("{}: {}", text(next, "id"), text(next, "text")),
                    };
                    format!("{}\n  {}\n  next: {next}", line(s), text(s, "path"))
                })
                .collect();
            let out = match blocks.is_empty() {
                true => "no active specs; `kb spec new \"<title>\"` to start one".into(),
                false => blocks.join("\n\n"),
            };
            (Value::Array(active), out)
        }
    };
    crate::emit(args, value, || text);
    Ok(())
}
