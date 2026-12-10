//! The picker built into `kb` (spec 0004 R10): filter a list as you type, with a preview.

use std::collections::HashMap;
use std::io::{self, Write};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::{Attribute, Print, SetAttribute};
use crossterm::{cursor, execute, queue, terminal};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Rows above the list: what is typed, the count and the header.
const TOP: usize = 3;

/// What a key press asks for.
#[derive(Debug, PartialEq)]
enum Step {
    Stay,
    Accept,
    Abort,
}

struct State {
    labels: Vec<String>,
    multi: bool,
    query: String,
    /// indices into `labels` that match, best first
    found: Vec<usize>,
    cursor: usize,
    top: usize,
    marked: Vec<usize>,
    scrolled: usize,
}

impl State {
    fn new(labels: Vec<String>, multi: bool) -> Self {
        let found = (0..labels.len()).collect();
        let labels = labels.iter().map(|label| plain(label)).collect();
        State {
            labels,
            multi,
            query: String::new(),
            found,
            cursor: 0,
            top: 0,
            marked: Vec::new(),
            scrolled: 0,
        }
    }

    fn filter(&mut self) {
        let pattern = Pattern::parse(&self.query, CaseMatching::Smart, Normalization::Smart);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut buffer = Vec::new();
        let mut scored: Vec<(u32, usize)> = self
            .labels
            .iter()
            .enumerate()
            .filter_map(|(at, label)| {
                let score = pattern.score(Utf32Str::new(label, &mut buffer), &mut matcher)?;
                Some((score, at))
            })
            .collect();
        // best first, and otherwise the order they came in
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        self.found = scored.into_iter().map(|(_, at)| at).collect();
        (self.cursor, self.top, self.scrolled) = (0, 0, 0);
    }

    fn move_by(&mut self, rows: isize) {
        let last = self.found.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(rows).min(last);
        self.scrolled = 0;
    }

    fn mark(&mut self, then: isize) {
        let Some(&at) = self.found.get(self.cursor) else {
            return;
        };
        if !self.multi {
            return;
        }
        match self.marked.iter().position(|marked| *marked == at) {
            Some(had) => {
                self.marked.remove(had);
            }
            None => self.marked.push(at),
        }
        self.move_by(then);
    }

    fn press(&mut self, key: KeyEvent) -> Step {
        let held = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => return Step::Abort,
            KeyCode::Char('c' | 'g' | 'q') if held => return Step::Abort,
            KeyCode::Char('d') if held && self.query.is_empty() => return Step::Abort,
            KeyCode::Enter => return Step::Accept,
            KeyCode::Up if shift => self.scrolled = self.scrolled.saturating_sub(1),
            KeyCode::Down if shift => self.scrolled += 1,
            KeyCode::Up => self.move_by(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::Char('p' | 'k') if held => self.move_by(-1),
            KeyCode::Char('n' | 'j') if held => self.move_by(1),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::Tab => self.mark(1),
            KeyCode::BackTab => self.mark(-1),
            KeyCode::Backspace if self.query.pop().is_some() => self.filter(),
            KeyCode::Char('u') if held => {
                self.query.clear();
                self.filter();
            }
            KeyCode::Char('w') if held => {
                let kept = self.query.trim_end().rfind(' ').map_or(0, |at| at + 1);
                self.query.truncate(kept);
                self.filter();
            }
            KeyCode::Char(c) if !held => {
                self.query.push(c);
                self.filter();
            }
            _ => {}
        }
        Step::Stay
    }

    /// What Enter hands back: the marked lines, else the one under the cursor.
    fn chosen(&self) -> Vec<usize> {
        match self.marked.is_empty() {
            true => self.found.get(self.cursor).copied().into_iter().collect(),
            false => self.marked.clone(),
        }
    }

    /// The screen, row by row, and which row is highlighted.
    fn draw(
        &mut self,
        prompt: &str,
        header: &str,
        preview: &str,
        size: (usize, usize),
    ) -> (Vec<String>, Option<usize>) {
        let (width, height) = size;
        let listed = height.saturating_sub(TOP);
        self.top = self
            .top
            .min(self.cursor)
            .max((self.cursor + 1).saturating_sub(listed));
        // fzf's `right:60%`, where there is room for it
        let beside = !preview.is_empty() && width >= 40;
        let left = if beside { width * 2 / 5 } else { width };
        let lines: Vec<&str> = preview.lines().collect();
        self.scrolled = self.scrolled.min(lines.len().saturating_sub(1));

        let marks = match self.marked.len() {
            0 => String::new(),
            n => format!(" ({n})"),
        };
        let mut rows = vec![
            format!("{prompt}{}", self.query),
            format!("  {}/{}{marks}", self.found.len(), self.labels.len()),
            plain(header),
        ];
        rows.iter_mut().for_each(|row| *row = fit(row, width));
        for row in 0..listed {
            let at = self.found.get(self.top + row);
            let mut text = at.map_or_else(String::new, |&at| {
                let cursor = if self.top + row == self.cursor {
                    '>'
                } else {
                    ' '
                };
                let mark = if self.marked.contains(&at) { '*' } else { ' ' };
                fit(&format!("{cursor}{mark}{}", self.labels[at]), left)
            });
            if beside {
                text += &" ".repeat(left.saturating_sub(text.width()));
                let line = lines
                    .get(self.scrolled + row)
                    .map_or_else(String::new, |line| plain(line));
                text += &fit(&format!("| {line}"), width - left);
            }
            rows.push(text);
        }
        rows.truncate(height);
        let highlighted =
            (!self.found.is_empty() && listed > 0).then(|| TOP + self.cursor - self.top);
        (rows, highlighted)
    }
}

/// Text with nothing in it that would move the terminal's cursor or change its colours.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

/// As much of `text` as fits in `width` columns.
fn fit(text: &str, width: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|c| {
            used += c.width().unwrap_or(0);
            used <= width
        })
        .collect()
}

/// What was typed, and the lines picked (none if nothing matched).
pub struct Picked {
    pub query: String,
    pub lines: Vec<usize>,
}

/// Gives the terminal back however the picker ends.
struct Screen;

impl Screen {
    fn take() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Screen;
        execute!(io::stderr(), terminal::EnterAlternateScreen)?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stderr(), terminal::LeaveAlternateScreen, cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}

/// Let a person pick from `labels`; None if they leave. `preview` gives the text beside a line.
pub fn run(
    prompt: &str,
    header: &str,
    labels: Vec<String>,
    multi: bool,
    mut preview: impl FnMut(usize) -> String,
) -> io::Result<Option<Picked>> {
    let mut state = State::new(labels, multi);
    let mut seen = HashMap::new();
    let _screen = Screen::take()?;
    let mut out = io::stderr();
    loop {
        let size = match terminal::size() {
            Ok((width, height)) if width > 0 && height > 0 => (width.into(), height.into()),
            _ => (80, 24),
        };
        let shown = match state.found.get(state.cursor) {
            Some(&at) => seen.entry(at).or_insert_with(|| preview(at)).as_str(),
            None => "",
        };
        let (rows, highlighted) = state.draw(prompt, header, shown, size);
        let left = if shown.is_empty() || size.0 < 40 {
            size.0
        } else {
            size.0 * 2 / 5
        };
        // all in one write, so a redraw does not flicker
        let mut frame = Vec::new();
        queue!(frame, cursor::Hide)?;
        for row in 0..size.1 {
            queue!(
                frame,
                cursor::MoveTo(0, row as u16),
                terminal::Clear(terminal::ClearType::CurrentLine)
            )?;
            let text = rows.get(row).map_or("", String::as_str);
            if Some(row) == highlighted {
                let list = fit(text, left);
                queue!(
                    frame,
                    SetAttribute(Attribute::Reverse),
                    Print(&list),
                    SetAttribute(Attribute::Reset)
                )?;
                queue!(frame, Print(&text[list.len()..]))?;
            } else {
                queue!(frame, Print(text))?;
            }
        }
        let typing = (prompt.width() + state.query.width()).min(size.0.saturating_sub(1));
        queue!(frame, cursor::MoveTo(typing as u16, 0), cursor::Show)?;
        out.write_all(&frame)?;
        out.flush()?;

        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => match state.press(key) {
                Step::Stay => {}
                Step::Accept => {
                    return Ok(Some(Picked {
                        lines: state.chosen(),
                        query: state.query,
                    }))
                }
                Step::Abort => return Ok(None),
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(multi: bool) -> State {
        let labels = ["alpha one", "beta two", "gamma three"];
        State::new(labels.iter().map(|l| l.to_string()).collect(), multi)
    }

    fn press(state: &mut State, code: KeyCode) -> Step {
        state.press(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn typed(state: &mut State, text: &str) {
        text.chars()
            .for_each(|c| assert_eq!(press(state, KeyCode::Char(c)), Step::Stay));
    }

    fn ctrl(state: &mut State, c: char) -> Step {
        state.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    #[test]
    fn typing_filters_and_ranks() {
        let mut s = state(false);
        assert_eq!(s.chosen(), [0]);
        typed(&mut s, "gt");
        assert_eq!(s.chosen(), [2]);
        typed(&mut s, "zz");
        assert!(s.chosen().is_empty());
        ctrl(&mut s, 'u');
        assert_eq!((s.query.as_str(), s.found.len()), ("", 3));
        typed(&mut s, "two");
        press(&mut s, KeyCode::Backspace);
        assert_eq!((s.query.as_str(), s.chosen()), ("tw", vec![1]));
    }

    #[test]
    fn moves_within_the_list() {
        let mut s = state(false);
        press(&mut s, KeyCode::Up);
        assert_eq!(s.chosen(), [0]);
        press(&mut s, KeyCode::Down);
        ctrl(&mut s, 'n');
        press(&mut s, KeyCode::Down);
        assert_eq!(s.chosen(), [2]);
        ctrl(&mut s, 'p');
        assert_eq!(s.chosen(), [1]);
        // a single pick can't be marked
        press(&mut s, KeyCode::Tab);
        assert!(s.marked.is_empty());
    }

    #[test]
    fn tab_marks_several_in_the_order_taken() {
        let mut s = state(true);
        press(&mut s, KeyCode::Down);
        press(&mut s, KeyCode::Tab);
        press(&mut s, KeyCode::BackTab);
        assert_eq!(s.chosen(), [1, 2]);
        press(&mut s, KeyCode::Down);
        press(&mut s, KeyCode::Tab);
        assert_eq!(s.chosen(), [1], "tab again unmarks");
    }

    #[test]
    fn leaving() {
        let mut s = state(false);
        assert_eq!(press(&mut s, KeyCode::Enter), Step::Accept);
        assert_eq!(press(&mut s, KeyCode::Esc), Step::Abort);
        assert_eq!(ctrl(&mut s, 'c'), Step::Abort);
    }

    #[test]
    fn draws_the_list_beside_the_preview() {
        let mut s = state(false);
        let (rows, at) = s.draw(
            "pick> ",
            "enter: take it",
            "first\tline\n\x1b[31msecond",
            (80, 10),
        );
        assert!(rows[0].starts_with("pick> "));
        assert!(rows[1].contains("3/3"));
        assert!(rows[2].starts_with("enter: take it"));
        assert!(
            rows[3].starts_with("> alpha one") && rows[3].ends_with("| first line"),
            "{:?}",
            rows[3]
        );
        assert!(
            rows[4].starts_with("  beta two") && rows[4].ends_with("| [31msecond"),
            "no escapes: {:?}",
            rows[4]
        );
        assert_eq!(at, Some(3));
        assert!(rows.len() <= 10 && rows.iter().all(|row| row.chars().count() <= 80));
        // a long list scrolls to keep the cursor in view, and wide text is cut to fit
        let mut s = State::new(
            (0..50).map(|n| format!("{n} 漢字漢字漢字")).collect(),
            false,
        );
        (0..20).for_each(|_| assert_eq!(press(&mut s, KeyCode::Down), Step::Stay));
        let (rows, at) = s.draw("> ", "h", "", (12, 8));
        assert!(rows[at.unwrap()].starts_with("> 20 漢字"));
        assert!(rows
            .iter()
            .all(|row| unicode_width::UnicodeWidthStr::width(row.as_str()) <= 12));
    }
}
