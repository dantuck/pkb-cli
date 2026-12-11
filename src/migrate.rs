//! `kb migrate`: point everything a Python kb wrote at this kb. The Python kb's own migration
//! runs this after it has put the binary in place.
use std::path::PathBuf;
use std::process::ExitCode;

use crate::{config, service, setup};

/// The repos whose pre-commit hook kb knows to look at: the central one, this one, and those the
/// installed jobs work in.
fn repos() -> Vec<PathBuf> {
    let mut all = vec![config::home().join(".pkb")];
    all.extend(crate::root().ok());
    all.extend(service::kind().map(service::repos).unwrap_or_default());
    let mut seen = Vec::new();
    for repo in all {
        let repo = std::fs::canonicalize(&repo).unwrap_or(repo);
        if repo.join(".git").is_dir() && !seen.contains(&repo) {
            seen.push(repo);
        }
    }
    seen
}

pub fn run() -> ExitCode {
    let mut changed = false;
    let mut failed = false;
    for repo in repos() {
        match setup::repoint_hook(&repo) {
            Ok(true) => {
                changed = true;
                println!("repointed pre-commit hook in {}", repo.display());
            }
            Ok(false) => {}
            Err(why) => {
                failed = true;
                eprintln!("error: pre-commit hook in {}: {why}", repo.display());
            }
        }
    }
    match setup::refresh_skill() {
        Ok(Some(done)) => {
            changed = true;
            println!("{done}");
        }
        Ok(None) => {}
        Err(why) => {
            failed = true;
            eprintln!("error: the kb skill: {why}");
        }
    }
    if let Some(kind) = service::kind() {
        // what it refreshes, it says
        if let Err(why) = service::refresh(kind) {
            failed = true;
            eprintln!("error: {why}");
        }
    }
    let jobs = service::kind().is_some_and(|kind| !service::repos(kind).is_empty());
    if !changed && !failed && !jobs {
        println!("kb migrate: nothing to repoint");
    }
    ExitCode::from(u8::from(failed))
}
