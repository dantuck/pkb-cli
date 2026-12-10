//! `kb help`, `-h`, and what to say to a mistyped command. The pages are Python `kb`'s own.

const PAGES: &str = include_str!("help.txt");

/// (name, text) of every page.
fn pages() -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut rest = PAGES.strip_prefix("=== ").unwrap_or_default();
    std::iter::from_fn(move || {
        let (name, after) = rest.split_once('\n')?;
        let end = after.find("\n=== ").map_or(after.len(), |at| at + 1);
        let (text, next) = after.split_at(end);
        rest = next.strip_prefix("=== ").unwrap_or_default();
        Some((name, text))
    })
}

fn find(name: &str) -> Option<&'static str> {
    pages()
        .find(|(page, _)| *page == name)
        .map(|(_, text)| text)
}

/// The page for a command line, from `help.txt`: a subcommand's if it has one.
pub fn page(command: &str, rest: &[&str]) -> Option<&'static str> {
    let sub = rest
        .first()
        .and_then(|word| find(&format!("{command}-{word}")));
    sub.or_else(|| find(command))
}

/// The commands themselves, leaving out the pages of their subcommands.
fn commands() -> impl Iterator<Item = &'static str> {
    pages().filter_map(|(name, text)| {
        let own = text.starts_with(&format!("usage: kb {name} ")) || name == "open";
        (own && name != "kb").then_some(name)
    })
}

/// How many characters of `a` and `b` match, as difflib counts them: the longest run in common,
/// then the same again on each side of it.
fn matching(a: &[char], b: &[char]) -> usize {
    let (mut best, mut at, mut bt) = (0, 0, 0);
    let mut runs = vec![0; b.len() + 1];
    for (i, ours) in a.iter().enumerate() {
        for j in (0..b.len()).rev() {
            runs[j + 1] = if *ours == b[j] { runs[j] + 1 } else { 0 };
        }
        // earliest first on a tie
        for (j, run) in runs.iter().enumerate().skip(1) {
            if *run > best {
                (best, at, bt) = (*run, i + 1 - *run, j - *run);
            }
        }
    }
    if best == 0 {
        return 0;
    }
    best + matching(&a[..at], &b[..bt]) + matching(&a[at + best..], &b[bt + best..])
}

/// The command someone most likely meant, as Python's difflib picks it.
fn closest(word: &str) -> Option<&'static str> {
    let word: Vec<char> = word.chars().collect();
    commands()
        .map(|name| {
            let ours: Vec<char> = name.chars().collect();
            let ratio = 2.0 * matching(&ours, &word) as f64 / (ours.len() + word.len()) as f64;
            (ratio, name)
        })
        .filter(|(ratio, _)| *ratio >= 0.6)
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, name)| name)
}

/// What to print for a command that does not exist.
pub fn unknown(word: &str) -> String {
    let usage = find("kb")
        .and_then(|page| page.lines().next())
        .unwrap_or_default();
    let hint = closest(word).map_or_else(String::new, |name| format!(" -- did you mean '{name}'?"));
    format!("{usage}\nkb: unknown command '{word}'{hint}\nrun `kb help` to see all commands")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_page_for_a_command() {
        let first =
            |command, rest: &[&str]| page(command, rest).and_then(|text| text.lines().next());
        assert!(first("new", &["-h"]).is_some_and(|line| line.starts_with("usage: kb new ")));
        assert!(first("spec", &["new", "-h"])
            .is_some_and(|line| line.starts_with("usage: kb spec new ")));
        assert!(first("spec", &["-h"]).is_some_and(|line| line.starts_with("usage: kb spec ")));
        assert_eq!(first("nope", &["-h"]), None);
    }

    #[test]
    fn guesses_a_mistyped_command() {
        assert_eq!(closest("serch"), Some("search"));
        assert_eq!(closest("jurnal"), Some("journal"));
        assert_eq!(closest("zzzzzz"), None);
    }
}
