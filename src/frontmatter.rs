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

fn scalar(raw: &str) -> Value {
    let raw = raw.trim();
    let quoted = |quote| {
        raw.strip_prefix(quote)
            .and_then(|rest: &str| rest.strip_suffix(quote))
    };
    if matches!(raw, "" | "null" | "~") {
        Value::Null
    } else if let Some(inner) = quoted('"') {
        inner.replace("\\\"", "\"").into()
    } else if let Some(inner) = quoted('\'') {
        inner.replace("''", "'").into()
    } else {
        raw.into()
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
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
}
