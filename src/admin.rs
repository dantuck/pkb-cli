//! `kb config` and `kb secrets`.
use std::process::{Command, ExitCode};

use crate::{config, editor, failure};

/// Show the editor kb opens, or save one.
pub fn config(value: Option<&str>) -> ExitCode {
    let Some(value) = value else {
        let env = std::env::var("EDITOR").unwrap_or_default();
        let saved = config::load();
        let saved = saved
            .get("editor")
            .and_then(|editor| editor.as_str())
            .unwrap_or_default();
        match (env.is_empty(), saved.is_empty()) {
            (false, _) => println!("editor: {env}  (from $EDITOR)"),
            (true, false) => println!("editor: {saved}  (saved in {})", config::path().display()),
            (true, true) => println!("editor: not set"),
        }
        return ExitCode::SUCCESS;
    };
    let editor = value.trim();
    if !editor::usable(editor) {
        eprintln!(
            "error: '{value}' doesn't look like a usable editor command (empty, or can't be parsed -- check quoting)"
        );
        return ExitCode::FAILURE;
    }
    if let Err(why) = editor::save(editor) {
        return failure(false, &why);
    }
    println!("saved -- kb will use '{value}' whenever $EDITOR isn't set");
    editor::warn_if_missing(value);
    ExitCode::SUCCESS
}

/// Show the release channel, or save one.
pub fn channel(value: Option<&str>) -> ExitCode {
    let Some(value) = value else {
        let (channel, source) = config::channel();
        let from = match source {
            config::Source::Env => "from $PKB_CLI_CHANNEL".to_string(),
            config::Source::Saved => format!("saved in {}", config::path().display()),
            config::Source::Default => "the default".to_string(),
        };
        println!("channel: {channel}  ({from})");
        return ExitCode::SUCCESS;
    };
    match config::set_channel(value) {
        Ok(true) => {}
        Ok(false) => {
            eprintln!("error: channel must be 'beta' or 'stable', not '{value}'");
            return ExitCode::FAILURE;
        }
        Err(why) => return failure(false, &why),
    }
    println!("saved -- channel: {value}");
    if value == "beta" {
        println!(
            "a beta may write what stable does not read; `kb config channel stable` goes back"
        );
    }
    ExitCode::SUCCESS
}

/// Hand the encrypted secrets file to sops, which decrypts straight into the editor: the values
/// never pass through kb.
pub fn secrets() -> ExitCode {
    if !editor::which("sops") {
        eprintln!(
            "sops CLI not found -- install it to manage encrypted credentials (e.g. `brew install sops`), or export \
             PKB_MEMOS_URL/PKB_MEMOS_TOKEN/PKB_GITLAB_PROJECT directly instead."
        );
        return ExitCode::FAILURE;
    }
    let root = match crate::root() {
        Ok(root) => root,
        Err(why) => return failure(false, &why),
    };
    let rules = root.join(".sops.yaml");
    if !rules.exists() {
        eprintln!(
            "error: no .sops.yaml in {} -- this data repo isn't set up for sops-encrypted secrets yet. See pkb-cli's \
             templates/secrets.env.example and README.",
            root.display()
        );
        return ExitCode::FAILURE;
    }
    let mut sops = Command::new("sops");
    // sops looks for .sops.yaml from where it is run, so it is named outright
    sops.arg("--config")
        .arg(&rules)
        .arg(root.join(".pkb/secrets.enc.env"));
    use_age_key(&mut sops);
    if std::env::var_os("EDITOR").is_none() {
        if let Some(editor) = editor::chosen_or_ask() {
            sops.env("EDITOR", editor);
        }
    }
    run_in_our_place(sops)
}

/// Where the private key usually is; sops does not look there on a Mac.
pub fn use_age_key(command: &mut Command) {
    let key = config::home().join(".config/sops/age/keys.txt");
    if std::env::var_os("SOPS_AGE_KEY_FILE").is_none() && key.is_file() {
        command.env("SOPS_AGE_KEY_FILE", key);
    }
}

#[cfg(unix)]
fn run_in_our_place(mut command: Command) -> ExitCode {
    let why = std::os::unix::process::CommandExt::exec(&mut command);
    failure(false, &format!("couldn't run sops: {why}"))
}

#[cfg(not(unix))]
fn run_in_our_place(mut command: Command) -> ExitCode {
    match command.status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(why) => failure(false, &format!("couldn't run sops: {why}")),
    }
}
