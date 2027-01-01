//! `kb web`: a small HTTP server for the app in the browser, on this machine only.
//!
//! Like Python's, it answers one request on each connection.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use serde_json::{json, Value};

use crate::{folders, manage, runlog, web_api};

const APP: [(&str, &[u8]); 5] = [
    (
        "index.html",
        include_bytes!("../pkb_cli/templates/web/index.html"),
    ),
    ("app.js", include_bytes!("../pkb_cli/templates/web/app.js")),
    (
        "docs.js",
        include_bytes!("../pkb_cli/templates/web/docs.js"),
    ),
    (
        "style.css",
        include_bytes!("../pkb_cli/templates/web/style.css"),
    ),
    (
        "vendor/alpine.min.js",
        include_bytes!("../pkb_cli/templates/web/vendor/alpine.min.js"),
    ),
];
/// The folders of a data repo whose files may be fetched. Never .pkb.
const CONTENT: [&str; 9] = [
    "tutorials",
    "how-to",
    "reference",
    "explanation",
    "notes",
    "journal",
    "inbox",
    "sources",
    "assets",
];
/// For a file that came from elsewhere: opened by itself, an HTML or SVG one could otherwise run
/// script as this page.
pub const SANDBOX: &[(&str, &str)] = &[
    (
        "Content-Security-Policy",
        "sandbox; default-src 'none'; style-src 'unsafe-inline'",
    ),
    ("X-Content-Type-Options", "nosniff"),
];
const MAX_HEAD: u64 = 64 * 1024;
const MAX_BODY: u64 = 16 * 1024 * 1024;

pub enum Body {
    Bytes(Vec<u8>),
    File(std::fs::File),
}

pub enum Reply {
    Json(u16, Value),
    /// a file, perhaps in part, with extra headers
    File {
        name: PathBuf,
        body: Body,
        extra: &'static [(&'static str, &'static str)],
    },
    /// the stream of index versions
    Events(PathBuf),
}

pub fn error(status: u16, message: impl Into<String>) -> Reply {
    Reply::Json(status, json!({"error": message.into()}))
}

pub struct Request {
    pub method: String,
    /// as sent, still percent-encoded
    pub path: String,
    pub query: HashMap<String, String>,
    /// what was posted, if it was JSON, else an empty object
    pub body: Value,
    headers: HashMap<String, String>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first value of each name in a query string; empty values are left out.
fn query(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in text.split('&') {
        if let Some((name, value)) = pair.split_once('=').filter(|(_, value)| !value.is_empty()) {
            let plain = |part: &str| decode(&part.replace('+', " "));
            out.entry(plain(name)).or_insert_with(|| plain(value));
        }
    }
    out
}

/// A website that points its own name at 127.0.0.1 is same-origin to the browser, so without
/// this it could read every entry.
fn local_host(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(
        name.trim_matches(['[', ']']),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// A page can send a plain form post anywhere, so one that changes something must be our own.
/// Browsers always say where a cross-origin post comes from; other clients say nothing.
fn same_origin(request: &Request) -> bool {
    let Some(origin) = request.header("origin") else {
        return true;
    };
    let netloc = origin.split_once("://").map_or("", |(_, rest)| {
        rest.split(['/', '?', '#']).next().unwrap_or("")
    });
    Some(netloc) == request.header("host")
}

/// The first and last byte a `Range` header asks for, of a file of `size` bytes.
fn range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (first, rest) = header.strip_prefix("bytes=")?.split_once('-')?;
    let last: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let end = size.checked_sub(1)?;
    let (start, stop) = match (first.parse::<u64>().ok(), last.parse::<u64>().ok()) {
        (Some(start), stop) => (start, stop.unwrap_or(end)),
        (None, Some(length)) if first.is_empty() => (size.saturating_sub(length), end),
        _ => return None,
    };
    let start = start.min(end);
    Some((start, stop.min(end).max(start)))
}

fn content_type(name: &Path) -> &'static str {
    let extension = name
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "md" => "text/markdown",
        "txt" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// A file under `base`, refused if it leads anywhere else.
pub fn file_under(
    base: &Path,
    relative: &str,
    extra: &'static [(&'static str, &'static str)],
) -> Reply {
    let path = folders::normalize(&base.join(relative));
    let inside = folders::real(&path).starts_with(folders::real(base));
    match std::fs::File::open(&path) {
        Ok(file) if inside && path.is_file() => Reply::File {
            name: path,
            body: Body::File(file),
            extra,
        },
        _ => error(404, "not found"),
    }
}

/// The app's own files, and what the data repo holds in its content folders.
fn static_file(root: &Path, path: &str) -> Reply {
    // decode and normalize first, or "/sources/../.pkb/x" would pass for a content file
    let decoded = format!("/{}", decode(path).trim_start_matches('/'));
    let clean = folders::normalize(Path::new(&decoded))
        .to_string_lossy()
        .into_owned();
    let relative = match clean.trim_start_matches('/') {
        "" => "index.html",
        relative => relative,
    };
    let top = relative.split_once('/').map(|(top, _)| top);
    if top.is_some_and(|top| CONTENT.contains(&top)) {
        // attachments, but for PDFs: a browser will not show a sandboxed one
        let outside = matches!(top, Some("assets" | "sources"));
        let pdf = relative.to_ascii_lowercase().ends_with(".pdf");
        let extra = if outside && !pdf { SANDBOX } else { &[] };
        return file_under(root, relative, extra);
    }
    match APP.iter().find(|(name, _)| *name == relative) {
        Some((name, bytes)) => Reply::File {
            name: name.into(),
            body: Body::Bytes(bytes.to_vec()),
            extra: &[],
        },
        None => error(404, "not found"),
    }
}

fn answer(root: &Path, request: &Request) -> Reply {
    // before anything is served, so that no route can forget it
    if !local_host(request.header("host").unwrap_or_default()) {
        return error(403, "refused: open kb web by its 127.0.0.1 address");
    }
    let reading = request.method == "GET";
    if !reading && !same_origin(request) {
        return error(403, "cross-origin request refused");
    }
    let known = manage::answer(root, request).or_else(|| match reading {
        true => web_api::get(root, request),
        false => web_api::change(root, request),
    });
    if let Some(reply) = known {
        return reply;
    }
    let path = request.path.as_str();
    match reading {
        true => static_file(root, path),
        false => error(404, format!("no route for {} {path}", request.method)),
    }
}

/// None if what arrived is not a request.
fn receive(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream).take(MAX_HEAD);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?);
    let target = target.split('#').next().unwrap_or_default();
    let (path, text) = target.split_once('?').unwrap_or((target, ""));
    let (path, query) = (path.to_string(), query(text));
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| value.trim().to_string());
    }
    // read what was sent, or closing would reset the connection before the answer arrives
    let length: u64 = headers
        .get("content-length")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let mut sent = Vec::new();
    reader
        .into_inner()
        .take(length.min(MAX_BODY))
        .read_to_end(&mut sent)
        .ok()?;
    let body = serde_json::from_slice(&sent).unwrap_or_else(|_| json!({}));
    Some(Request {
        method,
        path,
        query,
        body,
        headers,
    })
}

fn head(stream: &mut impl Write, status: u16, headers: &[(&str, String)]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        201 => "Created",
        400 => "Bad Request",
        409 => "Conflict",
        403 => "Forbidden",
        404 => "Not Found",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let mut out = format!("HTTP/1.0 {status} {reason}\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    stream.write_all((out + "\r\n").as_bytes())
}

/// A `version` event on connecting and whenever the index changes, so open tabs reload.
fn events(stream: &mut TcpStream, db: &Path) -> std::io::Result<()> {
    let headers = [
        ("Content-Type", "text/event-stream".into()),
        ("Cache-Control", "no-cache".into()),
    ];
    head(stream, 200, &headers)?;
    let mut sent = None;
    loop {
        // missing while it is rebuilt: reported once it is back
        let version = std::fs::metadata(db).ok().and_then(|info| {
            let changed = info
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            Some(format!("{}-{}", changed.as_nanos(), info.len()))
        });
        match version.filter(|version| sent.as_ref() != Some(version)) {
            Some(version) => {
                stream.write_all(format!("event: version\ndata: {version}\n\n").as_bytes())?;
                sent = Some(version);
            }
            // a comment line, which is also how a closed tab is noticed
            None => stream.write_all(b": ping\n\n")?,
        }
        stream.flush()?;
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn send(stream: &mut TcpStream, request: &Request, reply: Reply) -> std::io::Result<()> {
    match reply {
        Reply::Json(status, value) => {
            let body = value.to_string();
            let headers = [
                ("Content-Type", "application/json".into()),
                ("Content-Length", body.len().to_string()),
            ];
            head(stream, status, &headers)?;
            stream.write_all(body.as_bytes())
        }
        Reply::Events(db) => events(stream, &db),
        Reply::File { name, body, extra } => {
            let size = match &body {
                Body::Bytes(bytes) => bytes.len() as u64,
                Body::File(file) => file.metadata()?.len(),
            };
            let asked = request
                .header("range")
                .and_then(|header| range(header, size));
            let (start, length) = asked.map_or((0, size), |(start, end)| (start, end - start + 1));
            let mut headers = vec![
                ("Content-Type", content_type(&name).to_string()),
                ("Content-Length", length.to_string()),
                ("Accept-Ranges", "bytes".to_string()),
            ];
            headers.extend(extra.iter().map(|(name, value)| (*name, value.to_string())));
            if let Some((start, end)) = asked {
                headers.push(("Content-Range", format!("bytes {start}-{end}/{size}")));
            }
            head(stream, if asked.is_some() { 206 } else { 200 }, &headers)?;
            match body {
                Body::Bytes(bytes) => {
                    stream.write_all(&bytes[start as usize..(start + length) as usize])
                }
                // copied in pieces: a video can be large
                Body::File(mut file) => {
                    file.seek(SeekFrom::Start(start))?;
                    std::io::copy(&mut file.take(length), stream).map(drop)
                }
            }
        }
    }
}

fn handle(root: &Path, mut stream: TcpStream) {
    let patience = Some(Duration::from_secs(60));
    // without these a stalled client keeps its thread for good
    if stream.set_read_timeout(patience).is_err() || stream.set_write_timeout(patience).is_err() {
        return;
    }
    let Some(request) = receive(&stream) else {
        return;
    };
    let reply = guarded(root, || answer(root, &request));
    // a failure here means the browser went away
    let _ = send(&mut stream, &request, reply);
}

/// The data repo of a kb web already listening there, if one is.
fn running_root(url: &str) -> Option<PathBuf> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .proxy(None)
        .build()
        .into();
    let text = agent
        .get(format!("{url}api/health"))
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let health: Value = serde_json::from_str(&text).ok()?;
    health["ok"]
        .as_bool()
        .filter(|ok| *ok)
        .and_then(|_| health["root"].as_str().map(PathBuf::from))
}

fn browse(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(opener).arg(url).output();
}

pub fn serve(root: &Path, port: u16, open_browser: bool) -> ExitCode {
    let url = format!("http://127.0.0.1:{port}/");
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(why) => {
            let Some(serving) = running_root(&url) else {
                eprintln!("error: can't bind 127.0.0.1:{port} -- {why}");
                return ExitCode::FAILURE;
            };
            // already running, perhaps as a service: just open it
            println!("kb web is already running at {url}");
            if folders::real(&serving) != folders::real(root) {
                eprintln!(
                    "note: it is serving {}, not {}",
                    serving.display(),
                    root.display()
                );
            }
            if open_browser {
                browse(&url);
            }
            return ExitCode::SUCCESS;
        }
    };
    println!("kb web running at {url} (Ctrl-C to stop)");

    if open_browser {
        browse(&url);
    }
    for stream in listener.incoming().flatten() {
        let root = root.to_path_buf();
        std::thread::spawn(move || handle(&root, stream));
    }
    ExitCode::SUCCESS
}

/// Answer, turning a crash into a 500 that `kb health` can report.
fn guarded(root: &Path, answer: impl FnOnce() -> Reply) -> Reply {
    let reply =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(answer)).unwrap_or_else(|crash| {
            let said = crash.downcast_ref::<&str>().map(ToString::to_string);
            error(
                500,
                said.or_else(|| crash.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "crashed".into()),
            )
        });
    if let Reply::Json(500, body) = &reply {
        let why = body["error"].as_str().unwrap_or_default().to_string();
        runlog::record(root, "web", false, &[why]);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_answered_and_recorded() {
        let dir = crate::testdir::TestDir::new();
        let root = dir.path("repo");
        let reply = guarded(&root, || panic!("out of cheese"));
        assert!(matches!(reply, Reply::Json(500, _)));
        let record = std::fs::read_to_string(root.join(".pkb/health/web.json")).expect("a record");
        assert!(record.contains("out of cheese"), "{record}");
        assert!(matches!(
            guarded(&root, || error(404, "no")),
            Reply::Json(404, _)
        ));
    }

    #[test]
    fn knows_a_loopback_name() {
        for ok in ["127.0.0.1:4173", "localhost", "[::1]:80"] {
            assert!(local_host(ok), "{ok}");
        }
        for bad in ["evil.example", "127.0.0.1.evil.example:80", ""] {
            assert!(!local_host(bad), "{bad}");
        }
    }

    #[test]
    fn reads_one_range() {
        assert_eq!(range("bytes=2-4", 10), Some((2, 4)));
        assert_eq!(range("bytes=7-", 10), Some((7, 9)));
        assert_eq!(range("bytes=-30", 10), Some((0, 9)));
        assert_eq!(range("bytes=20-30", 10), Some((9, 9)));
        assert_eq!(range("bytes=-", 10), None);
        assert_eq!(range("items=1-2", 10), None);
        assert_eq!(range("bytes=0-", 0), None);
    }

    #[test]
    fn reads_a_query() {
        let found = query("q=a+b%20c&q=2&empty=&x");
        assert_eq!(found.get("q").map(String::as_str), Some("a b c"));
        assert_eq!(found.len(), 1);
    }
}
