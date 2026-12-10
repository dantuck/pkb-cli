//! How `doctor`, `setup` and the project `check` commands print their findings.
use std::io::IsTerminal;

pub struct Todo {
    pub summary: String,
    pub fix: Option<String>,
    /// an extra nobody has to act on
    pub optional: bool,
    /// the one-line wording, where it isn't "summary -- run `fix`"
    pub text: Option<String>,
}

impl Todo {
    pub fn new(summary: impl Into<String>, fix: Option<&str>) -> Self {
        Todo {
            summary: summary.into(),
            fix: fix.map(str::to_string),
            optional: false,
            text: None,
        }
    }

    pub fn optional(summary: impl Into<String>, fix: Option<&str>) -> Self {
        Todo {
            optional: true,
            ..Self::new(summary, fix)
        }
    }
}

impl Todo {
    /// The finding on one line, as `kb web` shows it.
    pub fn line(&self) -> String {
        match (&self.text, &self.fix) {
            (Some(text), _) => text.clone(),
            (None, Some(fix)) => format!("{} -- run `{fix}`", self.summary),
            (None, None) => self.summary.clone(),
        }
    }
}

/// Symbols and colour on a terminal, plain markers anywhere else.
pub fn print(title: &str, ok: &[String], todo: &[Todo]) {
    let styled = std::io::stdout().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");
    // https://no-color.org
    let color = styled && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    let paint = |code: &str, text: &str| match color {
        true => format!("\x1b[{code}m{text}\x1b[0m"),
        false => text.to_string(),
    };
    let show = |symbol: &str, plain: &str, code: &str, summary: &str, fix: Option<&str>| {
        let mark = if styled { symbol } else { plain };
        let indent = " ".repeat(mark.chars().count() + 3);
        let summary = summary.replace('\n', &format!("\n{indent}"));
        println!("  {} {summary}", paint(code, mark));
        if let Some(fix) = fix {
            println!("{indent}  {}", paint("36", fix));
        }
    };
    println!("{}\n", paint("1", title));
    for item in ok {
        show("\u{2713}", "[ok]  ", "32", item, None);
    }
    let problems: Vec<&Todo> = todo.iter().filter(|t| !t.optional).collect();
    for item in &problems {
        show("!", "[todo]", "33", &item.summary, item.fix.as_deref());
    }
    if problems.len() < todo.len() {
        println!("\n{}", paint("1", "Optional"));
        for item in todo.iter().filter(|t| t.optional) {
            show("-", "[opt] ", "2", &item.summary, item.fix.as_deref());
        }
    }
    if !ok.is_empty() || !todo.is_empty() {
        println!();
    }
    match problems.len() {
        0 => println!("{}", paint("32", "All clear.")),
        n => {
            let needs = if n == 1 { " needs" } else { "s need" };
            println!("{}", paint("33", &format!("{n} item{needs} attention.")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_a_finding_on_one_line() {
        assert_eq!(
            Todo::new("no index", Some("kb index")).line(),
            "no index -- run `kb index`"
        );
        assert_eq!(Todo::new("broken", None).line(), "broken");
        let mut worded = Todo::optional("off", Some("kb remind install"));
        worded.text = Some("off (optional)".into());
        assert_eq!(worded.line(), "off (optional)");
    }
}
