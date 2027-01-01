//! `kb journal`: one file per day under journal/YYYY/MM/.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde_json::{json, Map, Value};

use crate::{index, modify, new, repo};

/// Where a day's entry lives, relative to the data repo.
pub fn path(day: NaiveDate) -> String {
    day.format("journal/%Y/%m/%Y-%m-%d.md").to_string()
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

fn fields(
    id: &str,
    title: &str,
    created: &str,
    tags: &[&str],
    links: &[String],
) -> Map<String, Value> {
    let value = json!({"id": id, "created": created, "updated": repo::now_iso(), "type": "journal",
                       "extension": "journal", "source": "manual", "source_id": null, "tags": tags,
                       "links": links, "title": title});
    value.as_object().cloned().unwrap_or_default()
}

fn make_parent(path: &Path) -> Result<(), String> {
    let parent = path.parent().unwrap_or(path);
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())
}

/// Create a day's entry if there is none. Returns its path either way.
pub fn ensure(root: &Path, day: NaiveDate) -> Result<PathBuf, String> {
    let file = root.join(path(day));
    if !file.exists() {
        let stamp = format!("{day}-{}", chrono::Local::now().format("%H%M"));
        let id = new::free_id(&stamp, &repo::ids(root));
        let title = day.to_string();
        make_parent(&file)?;
        modify::write(
            &file,
            &fields(&id, &title, &repo::now_iso(), &[], &[]),
            &format!("# {title}\n\n"),
        )?;
    }
    Ok(file)
}

/// The body with `text` added: a bullet for one line, a headed block for several.
pub fn appended(body: &str, time: &str, text: &str) -> String {
    let block = if text.contains('\n') {
        format!("## {time}\n\n{text}\n")
    } else {
        format!("- {time}  {text}\n")
    };
    format!("{}\n\n{block}", body.trim_end_matches('\n'))
}

/// Add `text` to a day's entry and commit. None if there is nothing to add, else (path, HH:MM).
pub fn append(root: &Path, day: NaiveDate, text: &str) -> Result<Option<(String, String)>, String> {
    let text = text.trim_matches('\n');
    if text.is_empty() {
        return Ok(None);
    }
    let file = ensure(root, day)?;
    let (mut fields, body) = modify::read(&file)?;
    let time = chrono::Local::now().format("%H:%M").to_string();
    modify::touch(&mut fields);
    modify::write(&file, &fields, &appended(&body, &time, text))?;
    index::saved(root, &format!("journal: {day}"));
    Ok(Some((path(day), time)))
}

fn names(dir: &Path, keep: impl Fn(&std::fs::DirEntry, &str) -> bool) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            keep(&entry, &name).then_some(name)
        })
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names
}

/// (file name without .md, path relative to the repo) of every journal file, newest first.
pub fn entries(root: &Path) -> Vec<(String, String)> {
    let journal = root.join("journal");
    let folder = |entry: &std::fs::DirEntry| entry.path().is_dir();
    let mut found = Vec::new();
    // numbered folders only: not journal/summaries/
    for year in names(&journal, |e, name| {
        folder(e) && name.bytes().all(|b| b.is_ascii_digit())
    }) {
        for month in names(&journal.join(&year), |e, _| folder(e)) {
            let dir = journal.join(&year).join(&month);
            for name in names(&dir, |_, name| name.ends_with(".md")) {
                let day = name.trim_end_matches(".md").to_string();
                found.push((day, format!("journal/{year}/{month}/{name}")));
            }
        }
    }
    found
}

/// The earlier days worth looking back on from `day`, with their labels.
fn look_back(day: NaiveDate) -> Vec<(String, NaiveDate)> {
    let mut days = Vec::new();
    days.extend(
        day.checked_sub_days(Days::new(7))
            .map(|d| ("1 week ago".to_string(), d)),
    );
    days.extend(
        day.checked_sub_months(Months::new(1))
            .map(|d| ("1 month ago".to_string(), d)),
    );
    for years in 1..=10 {
        let label = if years == 1 {
            "1 year ago".into()
        } else {
            format!("{years} years ago")
        };
        // chrono clamps Feb 29 to Feb 28, as kb does
        days.extend(
            day.checked_sub_months(Months::new(12 * years))
                .map(|d| (label, d)),
        );
    }
    days
}

/// Of the days to look back on, those that have an entry.
pub fn on_this_day(root: &Path, day: NaiveDate) -> Vec<(String, NaiveDate)> {
    let mut seen = Vec::new();
    look_back(day)
        .into_iter()
        .filter(|(_, earlier)| {
            let new = !seen.contains(earlier);
            seen.push(*earlier);
            new && root.join(path(*earlier)).exists()
        })
        .collect()
}

/// The month before the one `today` is in, or the one named YYYY-MM.
fn rollup_month(name: Option<&str>, today: NaiveDate) -> Option<(i32, u32)> {
    let month = match name {
        Some(name) => parse_date(&format!("{name}-1"))?,
        None => today.checked_sub_months(Months::new(1))?,
    };
    Some((month.year(), month.month()))
}

pub struct Rollup {
    pub id: String,
    pub path: PathBuf,
    pub month: String,
    pub entries: usize,
}

/// Write journal/summaries/YYYY-MM.md, the month's entries on one page.
pub fn rollup(root: &Path, name: Option<&str>) -> Result<Rollup, String> {
    let (year, month) = rollup_month(name, chrono::Local::now().date_naive()).ok_or_else(|| {
        format!(
            "invalid month '{}' -- expected YYYY-MM",
            name.unwrap_or_default()
        )
    })?;
    let label = format!("{year:04}-{month:02}");
    let none = || format!("no journal entries found for {label}");
    let dir = root.join(format!("journal/{year:04}/{month:02}"));
    let mut files = names(&dir, |_, name| name.ends_with(".md"));
    files.reverse();
    if files.is_empty() {
        return Err(none());
    }

    let (mut tags, mut ids, mut sections) =
        (BTreeMap::<String, usize>::new(), Vec::new(), Vec::new());
    for file in &files {
        let (fields, body) = modify::read(&dir.join(file))?;
        let day = file.trim_end_matches(".md");
        ids.extend(
            fields
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(String::from),
        );
        for tag in modify::list(&fields, "tags") {
            *tags.entry(tag).or_default() += 1;
        }
        let mut text = body.trim_matches('\n');
        if let Some(rest) = text.strip_prefix(&format!("# {day}")) {
            text = rest.trim_start_matches('\n');
        }
        let text = if text.trim().is_empty() {
            "(no content)"
        } else {
            text.trim()
        };
        sections.push(format!("## {day}\n\n{text}\n"));
    }

    let out = root.join(format!("journal/summaries/{label}.md"));
    // older versions wrote these under reference/: move one over when its month is redone
    let legacy = root.join(format!("reference/journal-summaries/{label}.md"));
    let prior = [&out, &legacy].into_iter().find(|path| path.exists());
    let previous = prior
        .map(|path| modify::read(path))
        .transpose()?
        .map(|(fields, _)| fields);
    let kept = |key: &str| previous.as_ref()?.get(key)?.as_str().map(String::from);
    let now = repo::now_iso();
    let (id, created) = match kept("id") {
        Some(id) => (id, kept("created").unwrap_or(now)),
        None => {
            let stamp = format!("{label}-01-0000");
            (new::free_id(&stamp, &repo::ids(root)), now)
        }
    };

    let mut body = format!("# Journal summary: {label}\n\n{} entries.\n", files.len());
    if !tags.is_empty() {
        let mut top: Vec<(&String, &usize)> = tags.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1));
        let top: Vec<String> = top
            .iter()
            .map(|(tag, count)| format!("{tag} ({count})"))
            .collect();
        body += &format!("tags: {}\n", top.join(", "));
    }
    body += &format!("\n---\n\n{}", sections.join("\n"));
    let title = format!("Journal summary: {label}");
    make_parent(&out)?;
    modify::write(
        &out,
        &fields(&id, &title, &created, &["journal-summary"], &ids),
        &body,
    )?;
    if prior == Some(&legacy) {
        std::fs::remove_file(&legacy).map_err(|error| error.to_string())?;
        if let Some(parent) = legacy.parent() {
            let _ = std::fs::remove_dir(parent); // only if that was the last one
        }
    }
    index::refresh(root);
    Ok(Rollup {
        id,
        path: out,
        month: label,
        entries: files.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn paths() {
        assert_eq!(path(day(2026, 1, 2)), "journal/2026/01/2026-01-02.md");
    }

    #[test]
    fn appends_a_bullet_or_a_block() {
        assert_eq!(
            appended("\n# d\n\n", "09:05", "one"),
            "\n# d\n\n- 09:05  one\n"
        );
        assert_eq!(appended("x\n", "09:05", "a\nb"), "x\n\n## 09:05\n\na\nb\n");
    }

    #[test]
    fn looks_back_a_week_a_month_and_years() {
        let got = look_back(day(2024, 3, 31));
        assert_eq!(got[0], ("1 week ago".to_string(), day(2024, 3, 24)));
        assert_eq!(got[1], ("1 month ago".to_string(), day(2024, 2, 29)));
        assert_eq!(got[2], ("1 year ago".to_string(), day(2023, 3, 31)));
        assert_eq!(got[11], ("10 years ago".to_string(), day(2014, 3, 31)));
        assert_eq!(look_back(day(2024, 2, 29))[2].1, day(2023, 2, 28));
    }

    #[test]
    fn rolls_up_last_month_unless_told() {
        assert_eq!(rollup_month(None, day(2026, 1, 15)), Some((2025, 12)));
        assert_eq!(
            rollup_month(Some("2026-3"), day(2026, 1, 15)),
            Some((2026, 3))
        );
        assert_eq!(rollup_month(Some("march"), day(2026, 1, 15)), None);
        assert_eq!(rollup_month(Some("2026-13"), day(2026, 1, 15)), None);
    }
}
