//! `kb service` and `kb sync-service` on the command line.
use std::process::ExitCode;

use crate::{service, Args};

pub fn flags(command: &str) -> &'static [&'static str] {
    match command {
        "sync-service" => &["--interval-minutes", "--repo"],
        _ => &["--port", "--repo"],
    }
}

/// None if `args` is not something this binary does.
pub fn run(command: &str, args: &Args) -> Option<ExitCode> {
    let [action] = args.words.as_slice() else {
        return None;
    };
    let timed = command == "sync-service";
    let job = if timed { &service::SYNC } else { &service::WEB };
    // `service install` and `refresh` start `kb web`, which is not ported yet
    let installs = timed && *action == "install";
    if !installs && !matches!(*action, "status" | "uninstall") {
        return None;
    }
    let minutes: u32 = match args.flag("--interval-minutes") {
        Some(text) => text.parse().ok()?,
        None => 60,
    };
    let Some(kind) = service::kind() else {
        let by_hand = if timed { "kb sync" } else { "kb web" };
        eprintln!(
            "error: `kb {command}` isn't supported on {} -- only macOS (launchd) and Linux (systemd --user) are \
             supported. See `{by_hand}` to run it by hand instead.",
            std::env::consts::OS
        );
        return Some(ExitCode::FAILURE);
    };
    let done = match *action {
        "status" => {
            return Some(
                match service::status(kind, job, &format!("kb {command} install")) {
                    true => ExitCode::SUCCESS,
                    false => ExitCode::FAILURE,
                },
            )
        }
        "uninstall" => service::uninstall(kind, job),
        _ => match service::repo(args.flag("--repo")) {
            Ok(root) => service::install(kind, job, &root, &["sync"], minutes)
                .map(|done| println!("{done}")),
            Err(error) => {
                eprintln!("{error}");
                return Some(ExitCode::FAILURE);
            }
        },
    };
    Some(done.map_or_else(
        |error| crate::failure(false, &error),
        |()| ExitCode::SUCCESS,
    ))
}
