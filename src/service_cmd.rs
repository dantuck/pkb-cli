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
    // refreshing covers every job, so only `service` has it
    let known =
        matches!(*action, "install" | "status" | "uninstall") || (!timed && *action == "refresh");
    if !known {
        return None;
    }
    let minutes: u32 = match args.flag("--interval-minutes") {
        Some(text) => text.parse().ok()?,
        None => 60,
    };
    let port: u16 = match args.flag("--port") {
        Some(text) => text.parse().ok()?,
        None => 4173,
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
        "refresh" => service::refresh(kind),
        _ => match service::repo(args.flag("--repo")) {
            Ok(root) => {
                let port = port.to_string();
                let web = ["web", "--port", &port, "--no-open"];
                let (run, every): (&[&str], _) = match timed {
                    true => (&["sync"], Some(minutes)),
                    false => (&web, None),
                };
                service::install(kind, job, &root, run, every).map(|done| println!("{done}"))
            }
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
