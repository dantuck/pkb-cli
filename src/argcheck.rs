//! Python `kb`'s argument rules, from `args.json`: what is refused and in which words, and the
//! one spelling of what is accepted.
use std::sync::OnceLock;

use serde_json::Value;

use crate::help;

const TAKES: &str = include_str!("args.json");

fn takes() -> &'static Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED.get_or_init(|| serde_json::from_str(TAKES).expect("args.json is JSON"))
}

#[cfg(test)]
fn switches() -> Vec<String> {
    let commands = takes().as_object().into_iter().flatten();
    let options =
        commands.flat_map(|(_, command)| command["options"].as_array().into_iter().flatten());
    let bare = options.filter(|option| option["value"] == "none");
    bare.map(|option| long(option).to_string()).collect()
}

/// An option's name: its long flag if it has one.
fn long(option: &Value) -> &str {
    let flags = option["flags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut flags: Vec<&str> = flags.collect();
    flags.sort_by_key(|flag| !flag.starts_with("--"));
    flags.first().copied().unwrap_or_default()
}

fn named(option: &Value) -> String {
    let flags: Vec<&str> = option["flags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    flags.join("/")
}

fn has_flag(option: &Value, flag: &str) -> bool {
    option["flags"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|f| f == flag)
}

/// Whether argparse would read this as an option rather than as a value.
fn option_like(arg: &str, options: &[Value]) -> bool {
    let known = || {
        // `--name=value`, or a short option with its value stuck to it
        let long = arg.split('=').next().unwrap_or(arg);
        let short = arg.get(..2).unwrap_or(arg);
        options
            .iter()
            .any(|option| has_flag(option, long) || has_flag(option, short))
    };
    arg.len() > 1
        && arg.starts_with('-')
        && arg.parse::<f64>().is_err()
        && (!arg.contains(' ') || known())
}

fn fits(name: &str, spec: &Value, value: &str) -> Result<(), String> {
    if spec["int"] == true && value.trim().parse::<i64>().is_err() {
        return Err(format!("argument {name}: invalid int value: '{value}'"));
    }
    if spec["float"] == true && value.trim().parse::<f64>().is_err() {
        return Err(format!("argument {name}: invalid float value: '{value}'"));
    }
    match spec["choices"].as_array() {
        Some(choices) if !choices.iter().any(|choice| choice == value) => {
            Err(invalid_choice(name, value, choices))
        }
        _ => Ok(()),
    }
}

fn invalid_choice(name: &str, value: &str, choices: &[Value]) -> String {
    let choices: Vec<String> = choices
        .iter()
        .filter_map(Value::as_str)
        .map(|c| format!("'{c}'"))
        .collect();
    format!(
        "argument {name}: invalid choice: '{value}' (choose from {})",
        choices.join(", ")
    )
}

/// The option `arg` names, with any value written on to it. Long options may be cut short.
fn find<'a>(
    arg: &str,
    options: &'a [Value],
) -> Result<Option<(&'a Value, Option<String>)>, String> {
    if !arg.starts_with("--") {
        let (flag, joined) =
            arg.split_at(arg.char_indices().nth(2).map_or(arg.len(), |(at, _)| at));
        let option = options.iter().find(|option| has_flag(option, flag));
        // "-p=1" says the same as "-p1"
        let joined = joined.strip_prefix('=').unwrap_or(joined);
        return Ok(option.map(|option| (option, (!joined.is_empty()).then(|| joined.to_string()))));
    }
    let (flag, joined) = match arg.split_once('=') {
        Some((flag, value)) => (flag, Some(value.to_string())),
        None => (arg, None),
    };
    if let Some(option) = options.iter().find(|option| has_flag(option, flag)) {
        return Ok(Some((option, joined)));
    }
    let like: Vec<&Value> = options
        .iter()
        .filter(|option| long(option).starts_with(flag))
        .collect();
    // every command also has `--help`
    let help = "--help".starts_with(flag);
    match like.as_slice() {
        [] => Ok(None),
        [option] if !help => Ok(Some((option, joined))),
        several => {
            let names = help
                .then_some("--help")
                .into_iter()
                .chain(several.iter().map(|option| long(option)));
            let names: Vec<&str> = names.collect();
            Err(format!(
                "ambiguous option: {arg} could match {}",
                names.join(", ")
            ))
        }
    }
}

struct Spelled {
    options: Vec<String>,
    words: Vec<String>,
    unknown: Vec<String>,
}

/// One command's own arguments.
fn parse(command: &Value, rest: &[&str]) -> Result<Spelled, String> {
    let empty = Vec::new();
    let options = command["options"].as_array().unwrap_or(&empty);
    let positionals = command["positionals"].as_array().unwrap_or(&empty);
    let mut out = Spelled {
        options: Vec::new(),
        words: Vec::new(),
        unknown: Vec::new(),
    };
    let (mut given, mut seen) = (Vec::new(), Vec::<&Value>::new());
    let mut args = rest.iter().copied().peekable();
    while let Some(arg) = args.next() {
        if arg == "--" {
            given.extend(args.by_ref());
            break;
        }
        if !option_like(arg, options) {
            given.push(arg);
            continue;
        }
        let Some((option, joined)) = find(arg, options)? else {
            out.unknown.push(arg.to_string());
            continue;
        };
        if let Some(other) = seen.iter().find(|other| {
            !option["group"].is_null()
                && other["group"] == option["group"]
                && other["flags"] != option["flags"]
        }) {
            return Err(format!(
                "argument {}: not allowed with argument {}",
                named(option),
                named(other)
            ));
        }
        seen.push(option);
        let value = match option["value"].as_str() {
            Some("none") => {
                if let Some(value) = joined {
                    return Err(format!(
                        "argument {}: ignored explicit argument '{value}'",
                        named(option)
                    ));
                }
                out.options.push(long(option).to_string());
                continue;
            }
            kind => {
                let next = joined.or_else(|| {
                    args.next_if(|next| !option_like(next, options))
                        .map(String::from)
                });
                match next {
                    Some(value) => value,
                    None if kind == Some("maybe") => String::new(),
                    None => {
                        return Err(format!("argument {}: expected one argument", named(option)))
                    }
                }
            }
        };
        fits(&named(option), option, &value)?;
        out.options.push(format!("{}={value}", long(option)));
    }

    // share the words out among the positionals
    let least = |spec: &Value| usize::from(spec["nargs"].is_null() || spec["nargs"] == "+");
    let (mut words, mut missing) = (given.into_iter(), Vec::new());
    for (at, spec) in positionals.iter().enumerate() {
        let name = spec["name"].as_str().unwrap_or_default();
        let later: usize = positionals[at + 1..].iter().map(least).sum();
        let spare = words.len().saturating_sub(later);
        let take = match spec["nargs"].as_str() {
            None => 1,
            Some("?") => spare.min(1),
            _ => spare,
        };
        let taken: Vec<&str> = words.by_ref().take(take).collect();
        if taken.len() < least(spec) {
            missing.push(name.to_string());
        }
        for word in taken {
            fits(name, spec, word)?;
            out.words.push(word.to_string());
        }
    }
    let wanted = options.iter().filter(|option| option["required"] == true);
    missing.extend(
        wanted
            .filter(|option| !seen.iter().any(|has| has["flags"] == option["flags"]))
            .map(named),
    );
    if !missing.is_empty() {
        return Err(format!(
            "the following arguments are required: {}",
            missing.join(", ")
        ));
    }
    out.unknown.extend(words.map(String::from));
    Ok(out)
}

/// argparse's report: the usage and what was wrong.
fn report(page: &str, error: &str) -> String {
    let usage = page.split("\n\n").next().unwrap_or_default().trim_end();
    let prog = usage
        .trim_start_matches("usage: ")
        .split(" [-h]")
        .next()
        .unwrap_or("kb");
    format!("{usage}\n{prog}: error: {error}")
}

/// The command line with options spelled out in full as `--name=value` ahead of the other
/// arguments, or what to print on stderr.
pub fn check(command: &str, rest: &[&str]) -> Result<Vec<String>, String> {
    let as_is = || rest.iter().map(|arg| arg.to_string()).collect();
    // what follows `bd` is bd's, and a command without rules is kb's own
    if command == "bd" || takes()[command].is_null() {
        return Ok(as_is());
    }
    let (mut name, mut rest, mut path, mut unknown) =
        (command.to_string(), rest, Vec::new(), Vec::new());
    loop {
        let rules = &takes()[name.as_str()];
        let sub = &rules["sub"];
        if sub.is_null() {
            break;
        }
        let page = help::page(&name, &[]).unwrap_or_default();
        let at = rest.iter().position(|arg| !arg.starts_with('-'));
        unknown.extend(
            rest[..at.unwrap_or(rest.len())]
                .iter()
                .map(|arg| arg.to_string()),
        );
        let Some(at) = at else {
            if sub["required"] == true {
                let what = sub["name"].as_str().unwrap_or_default();
                return Err(report(
                    page,
                    &format!("the following arguments are required: {what}"),
                ));
            }
            rest = &[];
            break;
        };
        let word = rest[at];
        let choices = sub["choices"].as_array().cloned().unwrap_or_default();
        if !choices.iter().any(|choice| choice == word) {
            let what = sub["name"].as_str().unwrap_or_default();
            return Err(report(page, &invalid_choice(what, word, &choices)));
        }
        name = format!("{name}-{word}");
        path.push(word.to_string());
        rest = &rest[at + 1..];
    }
    // a subcommand's page is found by its parent and name
    let page = match name.split_once('-') {
        Some((parent, sub)) if !path.is_empty() => help::page(parent, &[sub]),
        _ => help::page(&name, &[]),
    };
    let spelled = parse(&takes()[name.as_str()], rest)
        .map_err(|error| report(page.unwrap_or_default(), &error))?;
    unknown.extend(spelled.unknown);
    if !unknown.is_empty() {
        let top = help::page("kb", &[]).unwrap_or_default();
        let usage = top.lines().next().unwrap_or_default();
        return Err(format!(
            "{usage}\nkb: error: unrecognized arguments: {}",
            unknown.join(" ")
        ));
    }
    // an argument that looks like an option has to be told apart from one
    let marker = spelled
        .words
        .iter()
        .any(|word| word.starts_with("--"))
        .then(|| "--".to_string());
    Ok(path
        .into_iter()
        .chain(spelled.options)
        .chain(marker)
        .chain(spelled.words)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(line: &str) -> String {
        let words: Vec<&str> = line.split(' ').collect();
        match check(words[0], &words[1..]) {
            Ok(args) => args.join(" "),
            Err(why) => why.lines().last().unwrap_or_default().to_string(),
        }
    }

    #[test]
    fn spells_options_out() {
        assert_eq!(spelled("recent --lim 5"), "--limit=5");
        assert_eq!(spelled("todo -p0 -a title"), "--priority=0 --add=title");
        assert_eq!(spelled("journal -m"), "--add=");
        assert_eq!(
            spelled("journal 2026-01-01 -mhello"),
            "--add=hello 2026-01-01"
        );
        assert_eq!(spelled("setup -y"), "--yes");
        assert_eq!(
            check("journal", &["-mtwo words"]),
            Ok(vec!["--add=two words".to_string()])
        );
        assert_eq!(
            check("journal", &["-m", "- a list"]),
            Ok(vec!["--add=- a list".to_string()])
        );
        assert_eq!(spelled("spec new --json title"), "new --json title");
        assert_eq!(spelled("tag id add -- --x"), "-- id add --x");
        assert_eq!(spelled("bd list --anything"), "list --anything");
    }

    #[test]
    fn refuses_as_argparse_does() {
        assert_eq!(
            spelled("new how-to"),
            "kb new: error: the following arguments are required: title"
        );
        assert_eq!(spelled("recent --limit -3"), "--limit=-3");
        assert_eq!(
            spelled("tags x y"),
            "kb: error: unrecognized arguments: x y"
        );
        assert_eq!(
            spelled("folders add"),
            "kb folders add: error: the following arguments are required: path"
        );
    }

    #[test]
    fn handles_the_odd_spellings_as_argparse_does() {
        assert!(spelled("setup -y=1").ends_with("argument -y/--yes: ignored explicit argument '1'"));
        assert_eq!(spelled("todo -p=1"), "--priority=1");
        assert!(spelled("agents init --h")
            .ends_with("ambiguous option: --h could match --help, --hook"));
    }

    /// `Args::parse` has to know which options take no value.
    #[test]
    fn every_switch_is_known_to_the_parser() {
        for flag in switches() {
            assert!(
                crate::SWITCHES.contains(&flag.as_str()) || flag == "--json",
                "{flag}"
            );
        }
    }
}
