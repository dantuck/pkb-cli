//! The frontmatter format of pkb entries: a small `key: value` block, not full YAML.
use serde_json::{Map, Value};

/// (frontmatter, body), or why the text has no readable frontmatter.
pub fn parse(text: &str) -> Result<(Map<String, Value>, String), &'static str> {
    let lines: Vec<&str> = text.split('\n').collect();
    if !text.starts_with("---") || lines[0].trim() != "---" {
        return Err("missing frontmatter delimiter");
    }
    let end = 1 + lines[1..]
        .iter()
        .position(|line| line.trim() == "---")
        .ok_or("unterminated frontmatter block")?;
    let mut fields = Map::new();
    for line in &lines[1..end] {
        if line.trim().starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim();
            let value = match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                Some(inner) if inner.trim().is_empty() => Value::Array(Vec::new()),
                Some(inner) => inner.split(',').map(scalar).collect(),
                None => scalar(value),
            };
            fields.insert(key.trim().to_string(), value);
        }
    }
    Ok((fields, lines[end + 1..].join("\n")))
}

pub fn scalar(raw: &str) -> Value {
    let raw = raw.trim();
    let quoted = |quote| {
        raw.strip_prefix(quote)
            .and_then(|rest: &str| rest.strip_suffix(quote))
    };
    if matches!(raw, "" | "null" | "~") {
        Value::Null
    } else if let Some(inner) = quoted('"') {
        // what dump() writes; else hand-written, with a backslash that isn't an escape
        match serde_json::from_str::<String>(raw) {
            Ok(text) => text.into(),
            Err(_) => inner.replace("\\\"", "\"").into(),
        }
    } else if let Some(inner) = quoted('\'') {
        inner.replace("''", "'").into()
    } else {
        raw.into()
    }
}

/// The frontmatter block, byte for byte as Python writes it.
pub fn dump(fields: &Map<String, Value>) -> String {
    dump_keys(fields, FIELDS.into_iter())
}

/// The same for another kind of file, with its own keys in its own order.
pub fn dump_keys<'a>(fields: &Map<String, Value>, keys: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::from("---\n");
    for key in keys {
        let value = fields.get(key).unwrap_or(&Value::Null);
        let text = match value {
            Value::Array(items) => list(items),
            _ if key == "tags" || key == "links" => list(&[]),
            _ if key == "title" => quoted(&plain(value)),
            Value::Null => "null".into(),
            _ => {
                let text = plain(value);
                if text.is_empty()
                    || text.contains([':', '#', '[', ']', '{', '}'])
                    || text != text.trim()
                {
                    quoted(&text)
                } else {
                    text
                }
            }
        };
        out.push_str(&format!("{key}: {text}\n"));
    }
    out + "---\n"
}

const FIELDS: [&str; 10] = [
    "id",
    "created",
    "updated",
    "type",
    "extension",
    "source",
    "source_id",
    "tags",
    "links",
    "title",
];

fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn list(items: &[Value]) -> String {
    let items: Vec<String> = items
        .iter()
        .map(|item| {
            if item.is_null() {
                "None".into()
            } else {
                plain(item)
            }
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// A double-quoted string as Python's `json.dumps(..., ensure_ascii=False)` writes it.
fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::{dump, parse};
    use serde_json::json;

    fn fields(block: &str) -> serde_json::Value {
        serde_json::Value::Object(parse(&format!("---\n{block}\n---\n")).unwrap().0)
    }

    #[test]
    fn splits_frontmatter_from_body() {
        let (fm, body) = parse("---\nid: a\n---\n\n# T\n").unwrap();
        assert_eq!(fm["id"], "a");
        assert_eq!(body, "\n# T\n");
    }

    #[test]
    fn scalars() {
        let got = fields(
            "a: null\nb: ~\nc:\nd: \"say \\\"hi\\\": now\"\ne: 'it''s'\nf: plain: value\ng: \"",
        );
        let want = json!({"a": null, "b": null, "c": null, "d": "say \"hi\": now", "e": "it's",
                          "f": "plain: value", "g": "\""});
        assert_eq!(got, want);
    }

    #[test]
    fn lists() {
        let got = fields("a: []\nb: [x, \"y\", null]");
        assert_eq!(got, json!({"a": [], "b": ["x", "y", null]}));
    }

    #[test]
    fn keeps_key_order_and_skips_what_is_not_a_field() {
        let (fm, _) = parse("---\nz: 1\n# note: no\n\nnot a field\na: 2\n---\n").unwrap();
        assert_eq!(fm.keys().collect::<Vec<_>>(), ["z", "a"]);
    }

    #[test]
    fn malformed() {
        assert_eq!(
            parse("id: a\n").unwrap_err(),
            "missing frontmatter delimiter"
        );
        assert_eq!(
            parse("----\n---\n").unwrap_err(),
            "missing frontmatter delimiter"
        );
        assert_eq!(
            parse("---\nid: a\n").unwrap_err(),
            "unterminated frontmatter block"
        );
    }

    #[test]
    fn dumps_the_fields_in_order() {
        let fields = json!({"title": "A \"b\": c", "id": "x", "created": "2026-01-02T03:04:05+00:00",
                            "type": "how-to", "extension": null, "source": "manual", "tags": ["a", "b"]});
        assert_eq!(
            dump(fields.as_object().unwrap()),
            "---\nid: x\ncreated: \"2026-01-02T03:04:05+00:00\"\nupdated: null\ntype: how-to\nextension: null\n\
             source: manual\nsource_id: null\ntags: [a, b]\nlinks: []\ntitle: \"A \\\"b\\\": c\"\n---\n"
        );
    }

    #[test]
    fn quoted_text_survives_a_round_trip() {
        for title in [
            "caf\u{e9} \u{1F600}",
            "a \\ b",
            "say \"hi\": now",
            "tab\there",
            "C:\\new",
        ] {
            let block = dump(json!({ "title": title }).as_object().unwrap());
            assert_eq!(parse(&block).unwrap().0["title"], title, "{block}");
        }
    }

    #[test]
    fn writes_accented_characters_as_they_are() {
        let block = dump(json!({"title": "caf\u{e9}"}).as_object().unwrap());
        assert!(block.contains("title: \"caf\u{e9}\""), "{block}");
    }

    #[test]
    fn reads_escapes_written_by_older_versions_and_leaves_invalid_ones() {
        let got = fields(
            r#"a: "caf\u00e9 \ud83d\ude00"
b: "C:\path \"x\"""#,
        );
        assert_eq!(
            got,
            json!({"a": "caf\u{e9} \u{1F600}", "b": "C:\\path \"x\""})
        );
    }
}
