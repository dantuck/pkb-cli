//! Phone reminders through the user's own kb-push Cloudflare Worker.
use std::time::Duration;

use serde_json::{json, Map, Value};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{config, todos};

const TITLE_MAX_CHARS: usize = 200; // the Worker truncates to this too
const MAX_REMINDERS: usize = 500; // the Worker refuses an upload with more

/// https only, since the token goes in a header, except localhost for `wrangler dev`.
pub fn valid_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let local = matches!(host.as_str(), "localhost" | "127.0.0.1");
    let scheme = scheme.to_ascii_lowercase();
    !host.is_empty() && (scheme == "https" || (local && scheme == "http"))
}

/// The Worker's URL and sync token, if both are set.
pub fn settings() -> Option<(String, String)> {
    let saved = config::load();
    let get = |variable: &str, key: &str| {
        let env = std::env::var(variable).ok().filter(|v| !v.is_empty());
        env.or_else(|| saved.get("push")?[key].as_str().map(str::to_string))
            .unwrap_or_default()
    };
    let url = get("KB_PUSH_URL", "url").trim_end_matches('/').to_string();
    let token = std::env::var("KB_PUSH_TOKEN")
        .ok()
        .filter(|v| !v.is_empty());
    let token = token
        .or_else(|| {
            saved.get("push")?["sync_token"]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_default();
    (!url.is_empty() && !token.is_empty()).then_some((url, token))
}

fn change(apply: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<(), String> {
    let _lock = config::lock()?;
    let mut saved = config::load();
    if apply(&mut saved) {
        config::save(saved)?;
    }
    Ok(())
}

pub fn save_settings(url: &str, token: &str) -> Result<(), String> {
    let push = json!({"url": url.trim_end_matches('/'), "sync_token": token});
    change(|saved| {
        saved.insert("push".into(), push);
        true
    })
}

pub fn disable() -> Result<(), String> {
    change(|saved| saved.remove("push").is_some())
}

pub fn offer_declined() -> bool {
    config::load()
        .get("push_offer_declined")
        .and_then(Value::as_bool)
        .unwrap_or_default()
}

/// So that `kb update` offers once.
pub fn decline_offer() -> Result<(), String> {
    change(|saved| {
        saved.insert("push_offer_declined".into(), true.into());
        true
    })
}

/// What the Worker should know about each unclosed TODO. A snoozed one reports when its snooze
/// ends; one snoozed with no end is left out. Dated ones come first, so the cap never drops a
/// reminder for the sake of an undated TODO.
fn snapshot(issues: &[Value]) -> Vec<Value> {
    let mut out: Vec<(bool, i64, Value)> = Vec::new();
    for issue in issues {
        let when = todos::remind_at(issue);
        if when.is_none() && matches!(issue["status"].as_str(), Some("closed" | "deferred")) {
            continue;
        }
        let priority = &issue["priority"];
        let priority = priority
            .as_i64()
            .or_else(|| priority.as_str()?.trim().parse().ok())
            .unwrap_or(2)
            .clamp(0, 4);
        let title: String = issue["title"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(TITLE_MAX_CHARS)
            .collect();
        let due = when.map(|when| when.timestamp());
        let labels = issue["labels"].as_array().cloned().unwrap_or_default();
        let reminder = json!({
            "id": issue["id"], "title": title, "due_at": due, "priority": priority, "labels": labels,
        });
        out.push((due.is_none(), priority, reminder));
    }
    out.sort_by_key(|(undated, priority, _)| (*undated, *priority));
    out.into_iter()
        .map(|(_, _, reminder)| reminder)
        .take(MAX_REMINDERS)
        .collect()
}

/// The status and JSON of one request; the error if the Worker could not be reached.
fn request(
    (url, token): &(String, String),
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<(u16, Value), String> {
    // the operating system verifies certificates, as behind a TLS-inspecting proxy it must
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        // Cloudflare's bot rules reject some default agents
        .user_agent("kb-cli")
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .build()
        .into();
    let request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{url}{path}"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    let sent = match body {
        Some(body) => request
            .body(body.to_string())
            .map(|request| agent.run(request)),
        None => request.body(()).map(|request| agent.run(request)),
    };
    let mut response = sent
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    Ok((
        status,
        serde_json::from_str(&text).unwrap_or_else(|_| json!({})),
    ))
}

fn refused(status: u16, payload: &Value) -> String {
    let said = payload["error"].as_str().filter(|e| !e.is_empty());
    said.map_or_else(
        || format!("the Worker answered HTTP {status}"),
        str::to_string,
    )
}

/// The Worker's answer to a request it accepted, else what went wrong.
fn call(
    config: Option<&(String, String)>,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let saved = settings();
    let Some(config) = config.or(saved.as_ref()) else {
        return Err("phone reminders aren't set up -- `kb remind push setup <worker-url>`".into());
    };
    let (status, payload) = request(config, method, path, body)
        .map_err(|error| format!("couldn't reach the Worker: {error}"))?;
    match status {
        200 => Ok(payload),
        401 => Err("the Worker rejected the sync token -- run `kb remind push setup` again".into()),
        status => Err(refused(status, &payload)),
    }
}

/// Replace the Worker's reminders with the current ones.
pub fn sync(issues: &[Value]) -> Result<String, String> {
    let reminders = snapshot(issues);
    let upload = |reminders: &[Value]| {
        call(
            None,
            "PUT",
            "/api/sync",
            Some(&json!({"reminders": reminders})),
        )
    };
    let Err(error) = upload(&reminders) else {
        return Ok(format!(
            "synced {} reminder(s) to your phone",
            reminders.len()
        ));
    };
    let dated: Vec<Value> = reminders
        .iter()
        .filter(|r| !r["due_at"].is_null())
        .cloned()
        .collect();
    // a Worker deployed before undated TODOs refuses the whole upload
    if error.contains("integer due_at") && dated.len() < reminders.len() {
        upload(&dated)?;
        return Ok(format!(
            "synced {} dated reminder(s) to your phone -- run `kb remind push deploy` to list undated TODOs too",
            dated.len()
        ));
    }
    Err(error)
}

/// What the phone asked for since last time. A Worker from before it could ask answers 404.
pub fn actions() -> Result<Vec<Value>, String> {
    let Some(config) = settings() else {
        return Ok(Vec::new());
    };
    let (status, payload) = request(&config, "GET", "/api/actions", None)
        .map_err(|error| format!("couldn't reach the Worker: {error}"))?;
    match status {
        404 => Ok(Vec::new()),
        200 => {
            let asked = payload["actions"].as_array().cloned().unwrap_or_default();
            Ok(asked.into_iter().filter(Value::is_object).collect())
        }
        status => Err(refused(status, &payload)),
    }
}

/// Tell the Worker these requests are done, so they aren't handed out again.
pub fn acknowledge(ids: &[i64]) {
    if !ids.is_empty() {
        // if this fails they are handed out again
        let _ = call(None, "POST", "/api/actions/ack", Some(&json!({"ids": ids})));
    }
}

/// Every subscribed phone.
pub fn devices() -> Result<Vec<Value>, String> {
    let payload = call(None, "GET", "/api/devices", None)?;
    Ok(payload["devices"].as_array().cloned().unwrap_or_default())
}

pub fn remove_device(id: u64) -> Result<String, String> {
    call(None, "DELETE", "/api/devices", Some(&json!({"id": id})))?;
    Ok(format!("removed device {id}"))
}

/// Whether the URL and token work, before they are saved.
pub fn verify(url: &str, token: &str) -> Result<Value, String> {
    let config = (url.trim_end_matches('/').to_string(), token.to_string());
    call(Some(&config), "GET", "/api/status", None)
}

/// A line about the Worker and its phones; an error if something needs attention.
pub fn status() -> Result<String, String> {
    let Some((url, token)) = settings() else {
        return Err(
            "phone reminders aren't set up (optional) -- `kb remind push setup <worker-url>`"
                .into(),
        );
    };
    let payload = verify(&url, &token).map_err(|error| format!("phone reminders: {error}"))?;
    let phones = payload["subscriptions"].as_u64().unwrap_or_default();
    if phones == 0 {
        return Err(format!(
            "phone reminders: the Worker is up but no phone is subscribed -- open {url} on your phone and tap \
             Enable notifications"
        ));
    }
    let tracked = payload["reminders"].as_u64().unwrap_or_default();
    Ok(format!(
        "phone reminders: {phones} phone(s) subscribed, {tracked} reminder(s) tracked"
    ))
}

/// Ask the Worker to push a test notification to every phone.
pub fn send_test() -> Result<String, String> {
    let payload = call(None, "POST", "/api/test", None)?;
    let count = |key: &str| payload[key].as_u64().unwrap_or_default();
    if count("delivered") > 0 {
        return Ok(format!(
            "sent a test push to {} phone(s)",
            count("delivered")
        ));
    }
    if count("failed") == 0 && count("removed") == 0 {
        let url = settings().map(|(url, _)| url).unwrap_or_default();
        return Err(format!(
            "no phone is subscribed -- open {url} on your phone and tap Enable notifications"
        ));
    }
    Err("the push service didn't accept the test -- re-subscribe from your phone's page and try again".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_https_and_localhost_only() {
        for ok in [
            "https://kb.example.workers.dev",
            "HTTPS://x.dev/",
            "http://127.0.0.1:8787",
            "http://localhost",
        ] {
            assert!(valid_url(ok), "{ok}");
        }
        for bad in [
            "http://example.com",
            "http://localhost@example.com",
            "https://",
            "ftp://localhost",
            "x.dev",
            "",
        ] {
            assert!(!valid_url(bad), "{bad}");
        }
    }

    #[test]
    fn sends_dated_first_and_leaves_out_what_will_not_come_due() {
        let issues = [
            json!({"id": "a", "title": "t".repeat(300), "priority": 9}),
            json!({"id": "b", "title": "b", "priority": "1", "due_at": "2030-01-02T03:04:00Z", "labels": ["x"]}),
            json!({"id": "c", "status": "deferred"}),
            json!({"id": "d", "status": "deferred", "defer_until": "2030-01-01T00:00:00Z"}),
        ];
        let sent = snapshot(&issues);
        let ids: Vec<_> = sent.iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["b", "d", "a"]);
        assert_eq!(
            sent[0],
            json!({"id": "b", "title": "b", "due_at": 1893553440, "priority": 1, "labels": ["x"]})
        );
        assert_eq!(
            (
                sent[2]["title"].as_str().unwrap().len(),
                &sent[2]["priority"]
            ),
            (200, &json!(4))
        );
    }
}
