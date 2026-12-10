//! How the project `check` commands print their findings.
use std::io::IsTerminal;

pub struct Todo {
    pub summary: String,
    pub fix: Option<String>,
}

/// Symbols and colour on a terminal, plain markers anywhere else.
pub fn print(title: &str, todo: &[Todo]) {
    let styled = std::io::stdout().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb");
    // https://no-color.org
    let color = styled && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    let paint = |code: &str, text: &str| match color {
        true => format!("\x1b[{code}m{text}\x1b[0m"),
        false => text.to_string(),
    };
    let (mark, width) = if styled { ("!", 1) } else { ("[todo]", 6) };
    let indent = " ".repeat(width + 3);
    println!("{}\n", paint("1", title));
    for item in todo {
        let summary = item.summary.replace('\n', &format!("\n{indent}"));
        println!("  {} {summary}", paint("33", mark));
        if let Some(fix) = &item.fix {
            println!("{indent}  {}", paint("36", fix));
        }
    }
    if !todo.is_empty() {
        println!();
    }
    match todo.len() {
        0 => println!("{}", paint("32", "All clear.")),
        n => {
            let needs = if n == 1 { " needs" } else { "s need" };
            println!("{}", paint("33", &format!("{n} item{needs} attention.")));
        }
    }
}
