//! AGENTS.md and CLAUDE.md for a project, and the opt-in Claude Code settings.
use std::path::Path;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::repo;

pub const BEGIN: &str = "<!-- kb:begin (managed by `kb agents init`; edit outside this block) -->";
const END: &str = "<!-- kb:end -->";
const AGENTS_BLOCK: &str = r##"{begin}
## Docs and specs (Diataxis + spec-driven)

Project docs live in `docs/`, organised by [Diataxis](https://diataxis.fr/):
`tutorials/` (learning), `how-to/` (tasks), `reference/` (facts), `explanation/` (why).
Put new docs in the quadrant that matches the reader's need; do not mix them.

- Specs: `docs/specs/NNNN-slug.md`. Decisions: `docs/decisions/NNNN-slug.md`.
- **Start of every session:** run `kb spec resume` and continue the active spec.
- **Before non-trivial work:** find a spec (`kb spec list`) or write one (`kb spec new "<title>"`).
  Get it approved by the user before implementing. Never start from an unapproved spec.
- Move it forward with `kb spec status <id> approved|implementing|done`. Tick finished work
  with `kb spec task <id> <T-id>` as you go, not at the end.
- Record a significant choice with `kb adr new "<title>"`, and link it from the spec.
- Change behaviour: update the spec first, then the code. Update `reference/` and `how-to/`
  docs in the same change. `kb docs search "<q>"` finds existing pages, `kb docs new <type> "<title>"`
  adds one in the right quadrant, `kb docs check` flags misfiled or unlinked pages.
- Add `--json` to `kb` commands and parse the result.

## Tasks and status

The spec holds the plan; TODOs hold the work and its status. Use both.

- Once a spec is approved, run `kb spec todos <id>`. The issues go in this project's own beads
  store if it has one (use `bd` for them), otherwise in kb's shared list (use `kb bd`), labelled
  `{label}`.
- Starting a task: `kb bd update <bd-id> --claim`. Note progress and blockers with
  `kb bd comment <bd-id> "..."`.
- Finishing a task: `kb spec task <spec-id> <T-id>`, which ticks the spec and closes its issue.
  Do not close a spec's issue by hand.
- Work too small for a spec still gets a TODO: `kb todo -a "title" -l {label}`.
- At the start of a session, check `kb todo --json` for open `{label}` issues too.
{end}
"##;
const HOOK_COMMAND: &str = r#"command -v kb >/dev/null 2>&1 && kb spec resume --quiet || true"#;
const IMPORT: &str = "@AGENTS.md";
const GUARD_RULES: [&str; 2] = [
    "Bash(kb spec status * approved*)",
    "Bash(kb spec * --force*)",
];
const SETTINGS: &str = ".claude/settings.json";

fn name(root: &Path) -> String {
    root.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

fn block(root: &Path) -> String {
    // the label `kb spec todos` gives
    AGENTS_BLOCK
        .replace("{begin}", BEGIN)
        .replace("{end}", END)
        .replace("{label}", &name(root))
}

fn read(path: &Path) -> Result<String, String> {
    repo::read_text(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Whether CLAUDE.md has the line that imports AGENTS.md.
fn has_import(text: &str) -> bool {
    let line = Regex::new(&format!(r"(?m)^{IMPORT}\s*$")).expect("a valid pattern");
    line.is_match(text)
}

/// `text` with its kb block replaced by `block`, or with `block` added at the end.
fn merge_block(text: &str, block: &str) -> String {
    match (text.find(BEGIN), text.find(END)) {
        (Some(begin), Some(end)) if end > begin => {
            format!(
                "{}{}{}",
                &text[..begin],
                block.trim_end_matches('\n'),
                &text[end + END.len()..]
            )
        }
        _ => format!("{}\n\n{block}", text.trim_end_matches('\n')),
    }
}

// --------------------------------------------------------------------------- settings

/// .claude/settings.json (empty if there is none), or why it cannot be edited.
fn settings(root: &Path) -> Result<Map<String, Value>, String> {
    let path = root.join(SETTINGS);
    if !path.exists() {
        return Ok(Map::new());
    }
    let invalid = || format!("{SETTINGS} is not valid JSON");
    match serde_json::from_str(&read(&path).map_err(|_| invalid())?) {
        Ok(Value::Object(data)) => Ok(data),
        Ok(_) => Err(unexpected()),
        Err(_) => Err(invalid()),
    }
}

fn unexpected() -> String {
    format!("{SETTINGS} has an unexpected shape")
}

fn save(root: &Path, data: Map<String, Value>) -> Result<(), String> {
    let path = root.join(SETTINGS);
    std::fs::create_dir_all(root.join(".claude")).map_err(|error| error.to_string())?;
    let text = serde_json::to_string_pretty(&data).map_err(|error| error.to_string())?;
    write(&path, &(text + "\n"))
}

fn is_resume(hook: &Value) -> bool {
    hook["command"]
        .as_str()
        .is_some_and(|command| command.contains("kb spec resume"))
}

fn hook_installed(data: &Map<String, Value>) -> bool {
    let entries = data
        .get("hooks")
        .and_then(|hooks| hooks["SessionStart"].as_array());
    let mut hooks = entries
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["hooks"].as_array())
        .flatten();
    hooks.any(is_resume)
}

fn guard_installed(data: &Map<String, Value>) -> bool {
    let ask = data
        .get("permissions")
        .and_then(|permissions| permissions["ask"].as_array());
    GUARD_RULES
        .iter()
        .all(|rule| ask.is_some_and(|ask| ask.iter().any(|have| have == rule)))
}

/// Add the SessionStart hook, or bring an older one up to date. What was done, if anything.
fn install_hook(root: &Path) -> Result<Option<String>, String> {
    let by_hand = |why: String| Some(format!("{why}; add the SessionStart hook by hand"));
    let mut data = match settings(root) {
        Ok(data) => data,
        Err(why) => return Ok(by_hand(why)),
    };
    let installed = hook_installed(&data);
    let hooks = data.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else {
        return Ok(by_hand(unexpected()));
    };
    let Some(entries) = hooks
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return Ok(by_hand(unexpected()));
    };
    let message = if installed {
        let mut changed = false;
        for entry in entries.iter_mut() {
            for hook in entry
                .get_mut("hooks")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if is_resume(hook)
                    && !hook["command"]
                        .as_str()
                        .is_some_and(|c| c.contains("--quiet"))
                {
                    hook["command"] = HOOK_COMMAND.into();
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(None);
        }
        "updated the SessionStart hook to `kb spec resume --quiet`".to_string()
    } else {
        entries.push(json!({"hooks": [{"type": "command", "command": HOOK_COMMAND}]}));
        format!("added SessionStart hook (kb spec resume) to {SETTINGS}")
    };
    save(root, data)?;
    Ok(Some(message))
}

/// Ask the user before an agent approves a spec or forces past a gate.
fn install_guard(root: &Path) -> Result<Option<String>, String> {
    let by_hand = |why: String| Some(format!("{why}; add the permission rules by hand"));
    let mut data = match settings(root) {
        Ok(data) => data,
        Err(why) => return Ok(by_hand(why)),
    };
    let permissions = data.entry("permissions").or_insert_with(|| json!({}));
    let Some(permissions) = permissions.as_object_mut() else {
        return Ok(by_hand(unexpected()));
    };
    let Some(ask) = permissions
        .entry("ask")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return Ok(by_hand(unexpected()));
    };
    let missing: Vec<&str> = GUARD_RULES
        .into_iter()
        .filter(|rule| !ask.iter().any(|have| have == rule))
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }
    ask.extend(missing.into_iter().map(Value::from));
    save(root, data)?;
    Ok(Some(format!(
        "added permission prompts for `kb spec ... approved` and `--force` to {SETTINGS}"
    )))
}

// --------------------------------------------------------------------------- init and check

pub struct Finding {
    pub issue: &'static str,
    pub fix: &'static str,
}

pub struct Check {
    pub agents_md: bool,
    pub claude_md: bool,
    pub findings: Vec<Finding>,
}

impl Check {
    pub fn json(&self) -> Value {
        let findings: Vec<Value> = self
            .findings
            .iter()
            .map(|f| json!({"issue": f.issue, "fix": f.fix}))
            .collect();
        json!({"agents_md": self.agents_md, "claude_md": self.claude_md, "findings": findings})
    }
}

/// What is missing or out of date. Changes nothing.
pub fn check(root: &Path) -> Result<Check, String> {
    let (agents, claude) = (root.join("AGENTS.md"), root.join("CLAUDE.md"));
    let (agents_md, claude_md) = (agents.exists(), claude.symlink_metadata().is_ok());
    let mut findings = Vec::new();
    let mut add = |issue, fix| findings.push(Finding { issue, fix });
    if !agents_md {
        add("no AGENTS.md", "kb agents init");
    } else {
        let text = read(&agents)?;
        if !text.contains(BEGIN) {
            add("AGENTS.md has no kb workflow block", "kb agents init");
        } else if !text.contains(block(root).trim()) {
            add(
                "kb workflow block in AGENTS.md is out of date",
                "kb agents init",
            );
        }
    }
    if agents_md && claude_md && !claude.is_symlink() && !has_import(&read(&claude)?) {
        add(
            "CLAUDE.md does not import AGENTS.md, so the two can drift apart",
            "kb agents init --link",
        );
    }
    if agents_md && !claude_md {
        add(
            "no CLAUDE.md: recent Claude Code reads AGENTS.md as a fallback, older versions and some sessions do not",
            "kb agents init",
        );
    }
    let data = settings(root).unwrap_or_default();
    if root.join("docs/specs").is_dir() {
        if !hook_installed(&data) {
            add(
                "no SessionStart hook, so sessions only resume specs if the agent remembers to run `kb spec resume`",
                "kb agents init --hook",
            );
        }
        if !guard_installed(&data) {
            add(
                "an agent can approve its own spec; nothing asks you first",
                "kb agents init --guard",
            );
        }
    }
    Ok(Check {
        agents_md,
        claude_md,
        findings,
    })
}

/// Create or refresh AGENTS.md and make CLAUDE.md import it. What was done.
pub fn init(root: &Path, link: bool, hook: bool, guard: bool) -> Result<Vec<String>, String> {
    let (agents, claude) = (root.join("AGENTS.md"), root.join("CLAUDE.md"));
    let block = block(root);
    let mut actions: Vec<String> = Vec::new();
    if !agents.exists() {
        let intro = "One paragraph on what this project is, how to build and test it, and the conventions an agent \
                     can't infer from the code.";
        write(&agents, &format!("# {}\n\n{intro}\n\n{block}", name(root)))?;
        actions.push("created AGENTS.md".into());
    } else {
        let text = read(&agents)?;
        let merged = merge_block(&text, &block);
        if merged != text {
            write(&agents, &merged)?;
            actions.push("updated kb block in AGENTS.md".into());
        }
    }
    if claude.symlink_metadata().is_err() {
        write(&claude, &format!("{IMPORT}\n\n## Claude Code\n\n"))?;
        actions.push("created CLAUDE.md importing @AGENTS.md".into());
    } else if !claude.is_symlink() {
        let text = read(&claude)?;
        if !has_import(&text) {
            if link {
                write(&claude, &format!("{IMPORT}\n\n{text}"))?;
                actions.push("added @AGENTS.md import to CLAUDE.md".into());
            } else {
                actions.push(
                    "CLAUDE.md exists without an @AGENTS.md import; rerun with --link to add one"
                        .into(),
                );
            }
        }
    }
    if hook {
        actions.extend(install_hook(root)?);
    }
    if guard {
        actions.extend(install_guard(root)?);
    }
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_the_block() {
        let block = format!("{BEGIN}\nnew\n{END}\n");
        let old = format!("a\n{BEGIN}\nold\n{END}\nz\n");
        assert_eq!(
            merge_block(&old, &block),
            format!("a\n{BEGIN}\nnew\n{END}\nz\n")
        );
        assert_eq!(merge_block("a\n\n\n", &block), format!("a\n\n{block}"));
    }

    #[test]
    fn imports_are_a_whole_line() {
        assert!(has_import("x\n@AGENTS.md  \ny"));
        assert!(!has_import("see @AGENTS.md"));
    }
}
