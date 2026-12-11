//! `kb setup`: first run and repair. Safe to run again; every step checks first.
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::health::{self, Tools, HOOK_MARKER};
use crate::report::Todo;
use crate::{config, editor, git, index, notifier, report, service, worker_deploy};

const SKILL: &str = include_str!("../pkb_cli/skills/kb/SKILL.md");

/// Yes or no. Without a terminal, or with `--yes`, the default.
fn confirm(prompt: &str, default: bool, assume_yes: bool) -> bool {
    if assume_yes || !std::io::stdin().is_terminal() {
        return default;
    }
    print!("{prompt} [{}] ", if default { "Y/n" } else { "y/N" });
    let _ = std::io::stdout().flush();
    let answer = worker_deploy::read_line().to_lowercase();
    if answer.is_empty() {
        default
    } else {
        answer.starts_with('y')
    }
}

fn tilde(path: &Path) -> String {
    match path.strip_prefix(config::home()) {
        Ok(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// Make ~/.pkb, so that a new machine needs nothing done by hand first.
fn central() -> Result<PathBuf, String> {
    let central = config::home().join(".pkb");
    std::fs::create_dir_all(central.join(".pkb")).map_err(|error| error.to_string())?;
    if editor::which("git") && !central.join(".git").is_dir() {
        let made = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&central)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            return Err(format!("git init failed in {}", central.display()));
        }
    }
    Ok(central)
}

/// Where kb keeps the skill's text.
#[cfg(unix)]
fn skill_dir() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    data.unwrap_or_else(|| config::home().join(".local/share"))
        .join("pkb-cli/skills/kb")
}

/// Bring an installed skill up to date: rewrite it if this kb wrote it, and point Claude's link at
/// it if the link was made by a Python install. What it did, if it changed a link.
pub fn refresh_skill() -> Result<Option<String>, String> {
    #[cfg(unix)]
    {
        let io = |error: std::io::Error| error.to_string();
        let (source, link) = (skill_dir(), config::home().join(".claude/skills/kb"));
        let file = source.join("SKILL.md");
        let theirs = std::fs::read_link(&link)
            .ok()
            .filter(|target| *target != source && target.ends_with("skills/kb"));
        if theirs.is_some() {
            std::fs::create_dir_all(&source).map_err(io)?;
            std::fs::write(&file, SKILL).map_err(io)?;
            std::fs::remove_file(&link).map_err(io)?;
            std::os::unix::fs::symlink(&source, &link).map_err(io)?;
            return Ok(Some(format!("repointed kb skill -> {}", source.display())));
        }
        if file.is_file() {
            std::fs::write(file, SKILL).map_err(io)?;
        }
    }
    Ok(None)
}

/// Point the pre-commit hook of the repo at `root` at this kb, if it is one kb wrote and points
/// elsewhere. Whether it changed.
pub fn repoint_hook(root: &Path) -> Result<bool, String> {
    let wanted = health::hook_content()?;
    let (path, existing) = health::read_hook(root);
    match existing {
        Some(text) if text.contains(HOOK_MARKER) && text != wanted => {
            std::fs::write(&path, wanted).map_err(|error| error.to_string())?;
            #[cfg(unix)]
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .map_err(|error| error.to_string())?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The Claude Code skill: written where it stays across upgrades, and linked to from Claude's
/// folder if it already was or the user says yes.
#[cfg(unix)]
fn skill(assume_yes: bool, ok: &mut Vec<String>, todo: &mut Vec<Todo>) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    let source = skill_dir();
    let link = config::home().join(".claude/skills/kb");
    let points_at = std::fs::read_link(&link).ok();
    let write = || {
        std::fs::create_dir_all(&source)
            .and_then(|()| std::fs::write(source.join("SKILL.md"), SKILL))
            .map_err(io)
    };
    let make = || std::os::unix::fs::symlink(&source, &link).map_err(io);
    match points_at {
        Some(target) if target == source => {
            write()?;
            ok.push(format!("Claude Code skill ({})", tilde(&link)));
        }
        // our own link, from a Python or older install
        Some(target) if target.ends_with("skills/kb") => {
            write()?;
            std::fs::remove_file(&link).map_err(io)?;
            make()?;
            ok.push(format!("repointed kb skill -> {}", source.display()));
        }
        _ if link.symlink_metadata().is_ok() => todo.push(Todo::new(
            format!(
                "{} already exists and isn't this repo's skill -- remove it yourself if you want kb's version there",
                link.display()
            ),
            None,
        )),
        _ if confirm("Install the Claude Code skill for kb (lets Claude Code drive kb directly)?", false, assume_yes) => {
            write()?;
            std::fs::create_dir_all(link.parent().unwrap_or(&link)).map_err(io)?;
            make()?;
            ok.push(format!("installed kb skill -> {}", link.display()));
        }
        _ => {}
    }
    Ok(())
}

#[cfg(not(unix))]
fn skill(_assume_yes: bool, _ok: &mut Vec<String>, _todo: &mut Vec<Todo>) -> Result<(), String> {
    Ok(())
}

/// Install what is missing with brew, if wanted.
fn install_tools(
    tools: &mut Tools,
    args: (bool, bool),
    ok: &mut Vec<String>,
    todo: &mut Vec<Todo>,
) {
    let (assume_yes, no_install) = args;
    let missing: Vec<(&str, &str)> = health::installable()
        .into_iter()
        .filter(|(tool, _)| !tools.has(tool))
        .collect();
    if missing.is_empty() {
        ok.push("optional CLI tools installed".into());
        return;
    }
    if !editor::which("brew") {
        let list: Vec<String> = missing
            .iter()
            .map(|(tool, formula)| format!("{tool} (`{formula}`)"))
            .collect();
        todo.push(Todo::optional(
            format!("brew not found -- install manually: {}", list.join(", ")),
            None,
        ));
        return;
    }
    let names = missing
        .iter()
        .map(|(tool, _)| *tool)
        .collect::<Vec<_>>()
        .join(", ");
    let mut formulas: Vec<&str> = missing.iter().map(|(_, formula)| *formula).collect();
    formulas.sort_unstable();
    formulas.dedup();
    let prompt = format!("Install missing optional CLI deps via brew ({names})?");
    if no_install || !confirm(&prompt, true, assume_yes) {
        let fix = format!("brew install {}", formulas.join(" "));
        todo.push(Todo::optional(
            format!("skipped installing optional deps: {names}"),
            Some(&fix),
        ));
        return;
    }
    let installed = Command::new("brew").arg("install").args(&formulas).output();
    match installed {
        Ok(output) if output.status.success() => {
            ok.push(format!(
                "installed missing deps via brew: {}",
                formulas.join(", ")
            ));
            for (tool, _) in missing {
                tools.found(tool);
            }
        }
        Ok(output) => {
            let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
            let why = Some(said(&output.stderr))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| said(&output.stdout));
            todo.push(Todo::new(
                format!("brew install {} failed: {why}", formulas.join(" ")),
                None,
            ));
        }
        Err(error) => todo.push(Todo::new(
            format!("brew install {} failed: {error}", formulas.join(" ")),
            None,
        )),
    }
}

fn hook(root: &Path, ok: &mut Vec<String>, todo: &mut Vec<Todo>) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    if !root.join(".git").is_dir() {
        todo.push(Todo::new(
            "not a git repo (or .git not found here) -- pre-commit hook skipped",
            None,
        ));
        return Ok(());
    }
    let wanted = health::hook_content()?;
    let (path, existing) = health::read_hook(root);
    match existing {
        Some(text) if text == wanted => ok.push("pre-commit hook".into()),
        Some(text) if !text.contains(HOOK_MARKER) => {
            let shown = path.strip_prefix(root).unwrap_or(&path).display();
            todo.push(Todo::new(
                format!("{shown} exists and isn't our hook -- leaving it alone"),
                None,
            ));
        }
        existing => {
            std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(io)?;
            // it may be a broken link from an older setup
            if path.symlink_metadata().is_ok() {
                std::fs::remove_file(&path).map_err(io)?;
            }
            std::fs::write(&path, wanted).map_err(io)?;
            #[cfg(unix)]
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .map_err(io)?;
            let done = if existing.is_none() {
                "installed pre-commit hook"
            } else {
                "refreshed pre-commit hook path"
            };
            ok.push(done.into());
        }
    }
    // before anything commits by itself
    git::exclude(root);
    Ok(())
}

fn beads(root: &Path, assume_yes: bool, ok: &mut Vec<String>, todo: &mut Vec<Todo>) {
    if health::bd_store(root).0 {
        ok.push("local bd (beads) store".into());
    } else {
        let made = Command::new("bd")
            .args(["init", "--stealth", "--non-interactive"])
            .current_dir(root)
            .output();
        match made {
            Ok(output) if output.status.success() => {
                ok.push("initialized a local bd store (--stealth: excluded from git)".into());
            }
            Ok(output) => {
                let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
                let why = Some(said(&output.stderr))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| said(&output.stdout));
                todo.push(Todo::new(format!("bd init failed: {why}"), None));
            }
            Err(error) => todo.push(Todo::new(format!("bd init failed: {error}"), None)),
        }
    }
    // a job on a timer is not turned on unasked, even with --yes
    let line = match health::reminders() {
        Ok(line) => return ok.push(line),
        Err(line) => line,
    };
    let off = service::kind().filter(|kind| !service::state(*kind, &service::REMIND).installed);
    let prompt =
        "Check for due TODOs every 5 minutes and send desktop notifications (kb remind install)?";
    match off {
        Some(kind) if confirm(prompt, false, assume_yes) => {
            match service::install(kind, &service::REMIND, root, &["remind", "check"], Some(5)) {
                Err(error) => todo.push(Todo::new(
                    format!("kb remind install failed: {error}"),
                    None,
                )),
                Ok(_) => {
                    ok.push("installed the TODO reminder check (every 5 minutes)".into());
                    let (notified, note) = notifier::finish_install();
                    match notified {
                        true => ok.push(note),
                        false => todo.push(Todo::new(note, None)),
                    }
                }
            }
        }
        _ => todo.push(line),
    }
}

/// The sync sources that could run now.
fn ready(tools: &Tools) -> Vec<&'static str> {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let mut ready = Vec::new();
    if tools.has("bd") {
        ready.push("beads");
    }
    if set("PKB_GITHUB_REPO") && tools.signed_in("gh") {
        ready.push("github");
    }
    if set("PKB_GITLAB_PROJECT") && tools.signed_in("glab") {
        ready.push("gitlab");
    }
    if set("PKB_MEMOS_URL") && set("PKB_MEMOS_TOKEN") {
        ready.push("memos");
    }
    ready
}

pub fn run(assume_yes: bool, no_install: bool) -> Result<ExitCode, String> {
    let (mut ok, mut todo) = (Vec::new(), Vec::new());
    let root = match crate::root() {
        Ok(root) => root,
        Err(_) => {
            let root = central()?;
            ok.push(format!(
                "created central kb at {} (none found)",
                tilde(&root)
            ));
            root
        }
    };
    match editor::find("kb") {
        Some(kb) => ok.push(format!("kb on PATH ({})", tilde(&kb))),
        None => {
            let exe = crate::update::exe().unwrap_or_default();
            let folder = exe.parent().map(tilde).unwrap_or_default();
            todo.push(Todo::new(
                format!("`kb` isn't on your PATH -- add {folder} to PATH and open a new shell"),
                None,
            ))
        }
    }
    skill(assume_yes, &mut ok, &mut todo)?;

    let mut tools = Tools::look();
    install_tools(&mut tools, (assume_yes, no_install), &mut ok, &mut todo);

    hook(&root, &mut ok, &mut todo)?;

    let full = !index::file(&root).exists();
    match index::update_fetching(&root, full) {
        Ok(done) => {
            if let Some(why) = done.skipped {
                println!("semantic index skipped: {why}");
            }
            let how = if full { "built" } else { "refreshed" };
            ok.push(format!("search index {how}"));
        }
        Err(error) => {
            eprintln!("error: {error}");
            todo.push(Todo::new(
                "index build failed -- see the error above, then rebuild",
                Some("kb index --full"),
            ));
        }
    }

    health::semantic_check(&root, &mut ok, &mut todo);

    if tools.has("bd") {
        beads(&root, assume_yes, &mut ok, &mut todo);
    } else {
        let summary = "bd CLI not found -- only needed for local TODO tracking (kb sync beads)";
        todo.push(Todo::optional(summary, Some("brew install beads")));
    }

    // never touch or create real secrets
    match health::secrets(&root) {
        (true, true) => ok.push("secrets (.pkb/secrets.enc.env)".into()),
        (true, false) if tools.has("sops") => todo.push(Todo::optional(
            "no encrypted memos/gitlab/github credentials yet (expected keys: PKB_MEMOS_URL, PKB_MEMOS_TOKEN, \
             PKB_GITLAB_PROJECT, PKB_GITHUB_REPO)",
            Some("kb secrets"),
        )),
        (true, false) => todo.push(Todo::new(
            "sops CLI not found -- install it to use encrypted credentials, or export \
             PKB_MEMOS_URL/PKB_MEMOS_TOKEN/PKB_GITLAB_PROJECT/PKB_GITHUB_REPO directly",
            None,
        )),
        (false, _) => {}
    }

    todo.extend(health::forge_todos(&tools));
    todo.extend(health::search_tools_todo(&tools));
    let ready = ready(&tools);
    match ready.is_empty() {
        false => ok.push(format!("sync sources ready: {}", ready.join(", "))),
        true => todo.push(Todo::optional(
            "no sync source has credentials in this shell yet (memos/gitlab/github need env vars, see README \
             'Ingestion credentials')",
            None,
        )),
    }

    report::print("kb setup", &ok, &todo);
    Ok(match todo.iter().any(|t| t.summary.contains("failed")) {
        true => ExitCode::FAILURE,
        false => ExitCode::SUCCESS,
    })
}
