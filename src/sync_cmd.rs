//! `kb sync` and `kb push` on the command line.
use std::path::Path;
use std::process::{Command, ExitCode};

use crate::{config, editor, git, index, runlog, sync};

/// Each source runs as `kb __sync <name>`, so that `sops exec-env` can hand it the secrets
/// without them passing through this process.
pub fn run(root: &Path, source: &str) -> Result<ExitCode, String> {
    let all = source == "all";
    let targets: Vec<&str> = if all {
        sync::SOURCES.to_vec()
    } else {
        vec![source]
    };
    let secrets = root.join(".pkb/secrets.enc.env");
    let use_sops = editor::which("sops") && secrets.exists();
    let kb = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut failed = false;
    for target in &targets {
        println!("--- sync: {target} ---");
        let needs_sops = sync::uses_sops(target);
        let mut command = if use_sops && needs_sops {
            let kb = kb.to_string_lossy();
            let inner = shlex::try_join([kb.as_ref(), "__sync", target])
                .map_err(|error| error.to_string())?;
            let mut command = Command::new("sops");
            command.arg("exec-env").arg(&secrets).arg(inner);
            // where the private key usually is; sops does not look there on a Mac
            let key = config::home().join(".config/sops/age/keys.txt");
            if std::env::var_os("SOPS_AGE_KEY_FILE").is_none() && key.is_file() {
                command.env("SOPS_AGE_KEY_FILE", key);
            }
            command
        } else {
            let mut command = Command::new(&kb);
            command.args(["__sync", target]);
            command
        };
        command.env_remove("PKB_SYNC_ALL");
        // secrets that cannot be read (no sops) are a failure, not an unused source
        if all && (use_sops || !(needs_sops && secrets.exists())) {
            command.env("PKB_SYNC_ALL", "1");
        }
        command.current_dir(root);
        let output = command.output().map_err(|error| error.to_string())?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        print!("{text}");
        let job = format!("sync-{target}");
        if output.status.success() && text.starts_with("skipped, not configured:") {
            runlog::forget(root, &job);
        } else {
            let errors = if output.status.success() {
                Vec::new()
            } else {
                runlog::error_lines(&text)
            };
            runlog::record(root, &job, output.status.success(), &errors);
        }
        failed |= !output.status.success();
    }
    git::autocommit(root, &format!("sync: {}", targets.join(", ")));
    // synced files are written straight to disk, so index them now
    match index::update(root, false) {
        Ok(done) => println!(
            "index: {} added, {} updated, {} pruned, {} unchanged",
            done.added, done.updated, done.pruned, done.unchanged
        ),
        Err(error) => {
            println!("error: index failed: {error}");
            failed = true;
        }
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

pub fn push(root: &Path) -> Result<ExitCode, String> {
    if !root.join(".git").is_dir() {
        return Err("not a git repo".into());
    }
    let upstream = git::upstream(root)
        .ok_or("no upstream configured -- `git push -u <remote> <branch>` once to set one")?;
    if upstream.behind > 0 {
        println!(
            "note: {} commit(s) behind {} as of the last fetch -- push may be rejected; `git pull` first if so",
            upstream.behind, upstream.name
        );
    }
    if upstream.ahead == 0 {
        println!("up to date with {}", upstream.name);
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "pushing {} commit(s) to {}...",
        upstream.ahead, upstream.name
    );
    git::push(root)?;
    println!("pushed -> {}", upstream.name);
    Ok(ExitCode::SUCCESS)
}
