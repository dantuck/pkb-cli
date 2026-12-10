//! Search by meaning: a small static model run in-process, with one vector per entry in the search
//! index. Python `kb` uses the same model library, cache and tables.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use model2vec_rs::model::StaticModel;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use sha1::{Digest, Sha1};
use ureq::tls::{RootCerts, TlsConfig};

use crate::settings;

/// Tokens embedded per entry; static models just average, so longer is cheap.
const MAX_LENGTH: usize = 1024;
/// Cosine floor: below this a "match" is noise.
const MIN_SCORE: f32 = 0.15;
/// The usual constant of reciprocal-rank fusion.
const RRF_K: f64 = 60.0;
/// What a model2vec model is made of.
const FILES: [&str; 3] = ["config.json", "tokenizer.json", "model.safetensors"];

/// The model to use, or None if this data repo has switched meaning search off.
pub fn model(root: &Path) -> Option<String> {
    let config = settings::load(root);
    let section = &config["semantic"];
    if section["enabled"] == Value::Bool(false) {
        return None;
    }
    let set = std::env::var("PKB_SEMANTIC_MODEL")
        .ok()
        .filter(|name| !name.is_empty());
    set.or_else(|| section["model"].as_str().map(String::from))
}

/// Where Hugging Face's libraries cache models, going by the environment.
fn cache_dir(env: impl Fn(&str) -> Option<String>) -> PathBuf {
    let set = |name| {
        env(name)
            .filter(|value: &String| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(hub) = set("HF_HUB_CACHE").or_else(|| set("HUGGINGFACE_HUB_CACHE")) {
        return hub;
    }
    let home = || {
        set("HOME")
            .or_else(|| set("USERPROFILE"))
            .unwrap_or_default()
    };
    let caches = || set("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache"));
    set("HF_HOME")
        .unwrap_or_else(|| caches().join("huggingface"))
        .join("hub")
}

fn complete(dir: &Path) -> bool {
    FILES.iter().all(|file| dir.join(file).is_file())
}

/// The directory holding the model's files: `reference` itself, or its place in the cache. Only
/// `fetch` may download it.
pub fn dir(reference: &str, fetch: bool) -> Result<PathBuf, String> {
    if Path::new(reference).is_dir() {
        return Ok(reference.into());
    }
    let missing = |why: String| {
        format!(
            "model '{reference}' isn't available locally ({why}) -- run `kb index` once with network access to \
             fetch it, or point $PKB_SEMANTIC_MODEL at a local copy of the model directory"
        )
    };
    // a Hugging Face id, which also becomes part of a path and a URL
    let plain = |part: &str| {
        !part.starts_with('.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    if reference.is_empty() || reference.split('/').count() > 2 || !reference.split('/').all(plain)
    {
        return Err(missing("not a directory or a model id".into()));
    }
    let cache = cache_dir(|name| std::env::var(name).ok())
        .join(format!("models--{}", reference.replace('/', "--")));
    let cached = std::fs::read_to_string(cache.join("refs/main"))
        .ok()
        .map(|sha| cache.join("snapshots").join(sha.trim()))
        .filter(|dir| complete(dir));
    if let Some(dir) = cached {
        return Ok(dir);
    }
    let offline = std::env::var("HF_HUB_OFFLINE")
        .is_ok_and(|set| ["1", "on", "yes", "true"].contains(&set.to_lowercase().as_str()));
    match (fetch, offline) {
        (true, false) => download(reference, &cache).map_err(missing),
        (true, true) => Err(missing("HF_HUB_OFFLINE is set".into())),
        (false, _) => Err(missing("not downloaded yet".into())),
    }
}

/// Fetch the model into the cache. HTTPS is checked by the operating system.
fn download(reference: &str, cache: &Path) -> Result<PathBuf, String> {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .build()
        .into();
    let hub = std::env::var("HF_ENDPOINT").unwrap_or_else(|_| "https://huggingface.co".into());
    let token = std::env::var("HF_TOKEN")
        .ok()
        .filter(|token| !token.is_empty());
    let get = |path: String| {
        let request = agent.get(format!("{}/{path}", hub.trim_end_matches('/')));
        let request = match &token {
            Some(token) => request.header("Authorization", format!("Bearer {token}")),
            None => request,
        };
        request.call().map_err(|error| error.to_string())
    };
    let text = get(format!("api/models/{reference}/revision/main"))?
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    let revision: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let sha = revision["sha"]
        .as_str()
        .filter(|sha| !sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or("the model's revision is unreadable")?;

    let io = |error: std::io::Error| error.to_string();
    let dir = cache.join("snapshots").join(sha);
    std::fs::create_dir_all(&dir).map_err(io)?;
    for file in FILES {
        // under another name until it is whole
        let part = dir.join(format!("{file}.{}.part", std::process::id()));
        let done = get(format!("{reference}/resolve/{sha}/{file}")).and_then(|mut response| {
            let mut out = std::fs::File::create(&part).map_err(io)?;
            std::io::copy(&mut response.body_mut().as_reader(), &mut out).map_err(io)?;
            std::fs::rename(&part, dir.join(file)).map_err(io)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        done?;
    }
    std::fs::create_dir_all(cache.join("refs")).map_err(io)?;
    std::fs::write(cache.join("refs/main"), sha).map_err(io)?;
    Ok(dir)
}

/// Unit-length vectors, one per text. Loaded models are kept, for `kb web`.
fn encode(reference: &str, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    static MODELS: Mutex<Option<HashMap<PathBuf, StaticModel>>> = Mutex::new(None);
    let dir = dir(reference, false)?;
    let mut models = MODELS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let models = models.get_or_insert_with(HashMap::new);
    if !models.contains_key(&dir) {
        let loaded = StaticModel::from_pretrained(&dir, None, Some(true), None)
            .map_err(|error| format!("model '{reference}' can't be loaded: {error:#}"))?;
        models.insert(dir.clone(), loaded);
    }
    Ok(models[&dir].encode_with_args(texts, Some(MAX_LENGTH), 1024, Some(true)))
}

fn stored_model(db: &Connection) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT value FROM meta WHERE key = 'embed_model'",
        [],
        |row| row.get(0),
    )
    .optional()
}

/// Bring the vectors in line with `wanted` (id and text): drop those of entries that are gone or of
/// another model, and embed what changed. Returns how many were embedded.
pub fn sync(
    db: &mut Connection,
    reference: &str,
    wanted: &[(String, String)],
) -> Result<usize, String> {
    let sql = |error: rusqlite::Error| error.to_string();
    let other = stored_model(db)
        .map_err(sql)?
        .is_some_and(|stored| stored != reference);
    let have: HashMap<String, String> = match other {
        true => HashMap::new(),
        false => db
            .prepare("SELECT id, hash FROM embeddings")
            .and_then(|mut all| {
                all.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(sql)?,
    };
    // a later entry with the same id wins, as in the keyword index
    let wanted: HashMap<&str, &str> = wanted
        .iter()
        .map(|(id, text)| (id.as_str(), text.as_str()))
        .collect();
    let mut todo = Vec::new();
    for (id, text) in &wanted {
        let hash: String = Sha1::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if have.get(*id) != Some(&hash) {
            todo.push((*id, hash, text.to_string()));
        }
    }
    let vectors = match todo.is_empty() {
        true => Vec::new(),
        false => encode(
            reference,
            &todo
                .iter()
                .map(|(.., text)| text.clone())
                .collect::<Vec<_>>(),
        )?,
    };

    let tx = db.transaction().map_err(sql)?;
    if other {
        tx.execute("DELETE FROM embeddings", []).map_err(sql)?;
    }
    for id in have.keys().filter(|id| !wanted.contains_key(id.as_str())) {
        tx.execute("DELETE FROM embeddings WHERE id = ?", [id])
            .map_err(sql)?;
    }
    for ((id, hash, _), vector) in todo.iter().zip(&vectors) {
        let bytes: Vec<u8> = vector
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let insert = "INSERT OR REPLACE INTO embeddings (id, hash, vec) VALUES (?, ?, ?)";
        tx.execute(insert, params![id, hash, bytes]).map_err(sql)?;
    }
    if other || !todo.is_empty() {
        let set = "INSERT OR REPLACE INTO meta (key, value) VALUES ('embed_model', ?)";
        tx.execute(set, [reference]).map_err(sql)?;
    }
    tx.commit().map_err(sql)?;
    Ok(todo.len())
}

pub struct State {
    pub embedded: usize,
    pub total: usize,
    /// every entry has a vector, made by the configured model
    pub current: bool,
    pub stored: Option<String>,
}

pub fn state(db: &Connection, reference: &str) -> rusqlite::Result<State> {
    let count = |sql: &str| db.query_row(sql, [], |row| Ok(row.get::<_, i64>(0)?.max(0) as usize));
    let total = count("SELECT COUNT(*) FROM files")?;
    let embedded = count("SELECT COUNT(*) FROM files f JOIN embeddings e ON e.id = f.id")?;
    let stored = stored_model(db)?;
    let current = embedded == total && stored.as_deref().is_none_or(|model| model == reference);
    Ok(State {
        embedded,
        total,
        current,
        stored,
    })
}

/// The ids nearest in meaning to `query`, best first, among the entries `wanted` (given their
/// type and tags).
pub fn rank(
    db: &Connection,
    reference: &str,
    query: &str,
    wanted: impl Fn(&str, &str) -> bool,
    limit: usize,
) -> Result<Vec<String>, String> {
    let asked = encode(reference, &[query.to_string()])?
        .pop()
        .unwrap_or_default();
    let sql = |error: rusqlite::Error| error.to_string();
    let mut all = db
        .prepare("SELECT e.id, e.vec, f.type, f.tags FROM embeddings e JOIN files f ON f.id = e.id")
        .map_err(sql)?;
    let rows = all
        .query_map([], |row| {
            let kind: Option<String> = row.get(2)?;
            let tags: Option<String> = row.get(3)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                kind,
                tags,
            ))
        })
        .map_err(sql)?;
    let mut scored = Vec::new();
    for row in rows {
        let (id, bytes, kind, tags) = row.map_err(sql)?;
        // a vector of another size is from a model that has since changed
        if bytes.len() != asked.len() * 4
            || !wanted(
                kind.as_deref().unwrap_or_default(),
                tags.as_deref().unwrap_or_default(),
            )
        {
            continue;
        }
        let values = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b));
        let score: f32 = values.zip(&asked).map(|(a, b)| a * b).sum();
        if score >= MIN_SCORE {
            scored.push((score, id));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(scored.into_iter().take(limit).map(|(_, id)| id).collect())
}

/// Reciprocal-rank fusion of two best-first id lists.
pub fn fuse(keyword: &[String], meaning: &[String]) -> Vec<String> {
    let mut scores: Vec<(&String, f64)> = Vec::new();
    for ranked in [keyword, meaning] {
        for (position, id) in ranked.iter().enumerate() {
            let score = 1.0 / (RRF_K + position as f64 + 1.0);
            match scores.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, total)) => *total += score,
                None => scores.push((id, score)),
            }
        }
    }
    // ties stay in the order first seen
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    scores.into_iter().map(|(id, _)| id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_both_lists_agree_on_comes_first() {
        let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| id.to_string()).collect() };
        assert_eq!(
            fuse(&ids(&["a", "b", "c"]), &ids(&["c", "d"])),
            ids(&["c", "a", "b", "d"])
        );
        assert_eq!(fuse(&[], &ids(&["x"])), ids(&["x"]));
    }

    #[test]
    fn the_cache_is_where_hugging_face_puts_it() {
        let with = |set: &'static [(&str, &str)]| {
            cache_dir(move |name| {
                set.iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v.to_string())
            })
        };
        assert_eq!(
            with(&[("HOME", "/h")]),
            PathBuf::from("/h/.cache/huggingface/hub")
        );
        assert_eq!(
            with(&[("HOME", "/h"), ("XDG_CACHE_HOME", "/c")]),
            PathBuf::from("/c/huggingface/hub")
        );
        assert_eq!(
            with(&[("HF_HOME", "/f"), ("XDG_CACHE_HOME", "/c")]),
            PathBuf::from("/f/hub")
        );
        assert_eq!(
            with(&[("HF_HUB_CACHE", "/hub"), ("HF_HOME", "/f")]),
            PathBuf::from("/hub")
        );
    }
}
