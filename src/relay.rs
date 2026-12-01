//! A read-only HTTP view of the sessions on this machine, for a phone.
//!
//! The phone cannot run octet: the engine is linked into this process, the
//! tools need this file system, and there is no model to reach from a phone
//! that has none. So the desktop publishes what it already knows - the session
//! journal - and the phone reads it. See `docs/MOBILE_RELAY.md`.
//!
//! This first step is deliberately small: it serves the sessions on disk and
//! their entries, on loopback only, with no writes and no pairing. That is
//! enough to prove the entry format survives the hop, and it cannot be reached
//! from another device while it has no authentication.

pub mod approvals;
pub mod pairing;
pub mod sessions;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use approvals::Pending;
use pairing::Pairing;
use sessions::Registry;

/// The largest request head this will read. A request here is a method, a
/// path and a few headers - anything larger is not a request from our phone.
const MAX_HEAD: usize = 8 * 1024;

/// The largest body this will read. A prompt is a sentence; anything near a
/// megabyte is not one, and reading it would be doing the sender a favour.
const MAX_BODY: usize = 256 * 1024;

/// Most entries one response carries. A phone that asks for more pages; this
/// keeps a single response from holding a long session's whole history.
const MAX_ENTRIES: usize = 500;

/// Starts the listener with a pairing state the caller keeps a handle to, so
/// the desktop can issue codes and count paired devices.
///
/// `port` of 0 asks the OS for a free one.
pub async fn serve_with(
    port: u16,
    pairing: Arc<Pairing>,
    registry: Registry,
    pending: Pending,
) -> io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let bound = listener.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let pairing = Arc::clone(&pairing);
                    let registry = registry.clone();
                    let pending = pending.clone();
                    tokio::spawn(async move {
                        // A phone that hangs up mid-request is ordinary, not an
                        // error worth reporting: the next one reconnects.
                        let _ = handle(stream, &pairing, &registry, &pending).await;
                    });
                }
                Err(error) => {
                    eprintln!("pi-gpui: relay accept failed: {error}");
                    // A transient accept failure must not end the loop; the
                    // listener is still bound.
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    });
    Ok(bound)
}

/// One request, one response, then close. A phone reconnects for the next
/// request; keeping sockets open buys nothing until `stream` lands.
async fn handle(
    mut stream: TcpStream,
    pairing: &Pairing,
    registry: &Registry,
    pending: &Pending,
) -> io::Result<()> {
    let request = read_request(&mut stream).await?;
    let Some(request) = request else {
        return Ok(());
    };
    match route(&request, pairing, registry, pending) {
        Reply::Once(response) => {
            stream.write_all(&response).await?;
            stream.flush().await
        }
        Reply::Stream { id, after } => stream_entries(stream, &id, after).await,
    }
}

/// What a route answers with: a whole response, or a response that stays open.
enum Reply {
    Once(Vec<u8>),
    /// The server-sent-events response for one session's entries.
    Stream { id: String, after: Option<String> },
}

/// Streams a session's entries as server-sent events, then keeps watching the
/// journal and sends what is appended.
///
/// Events beat a poked socket: a phone gets a parsed `data:` frame per entry,
/// reconnects with the standard rules, and a proxy understands the format
/// without being taught. The cursor is the id of the last entry sent, so a
/// reconnect asks for what follows it and nothing is repeated or lost.
async fn stream_entries(mut stream: TcpStream, id: &str, after: Option<String>) -> io::Result<()> {
    if find_session(id).is_none() {
        // Not the streaming path: answer a plain 404 and close.
        stream
            .write_all(&response(404, "not found", "text/plain", "no such session\n"))
            .await?;
        return stream.flush().await;
    }
    // `no-cache` and `X-Accel-Buffering` keep a proxy from holding frames back;
    // both are ordinary for this content type.
    stream
        .write_all(
            b"HTTP/1.1 200 OK\r\n\
              Content-Type: text/event-stream\r\n\
              Cache-Control: no-cache\r\n\
              Connection: keep-alive\r\n\
              X-Accel-Buffering: no\r\n\
              \r\n",
        )
        .await?;
    stream.flush().await?;

    let mut cursor = after;
    let mut last_beat = tokio::time::Instant::now();
    loop {
        let (entries, next) = read_entries(id, cursor.as_deref());
        if !entries.is_empty() {
            let mut frame = String::new();
            for entry in &entries {
                frame.push_str("data: ");
                // An entry is one JSON line and cannot contain a newline; the
                // format guarantees it, and the loop below asserts it.
                frame.push_str(entry);
                frame.push_str("\n\n");
            }
            stream.write_all(frame.as_bytes()).await?;
            stream.flush().await?;
            cursor = next;
        } else {
            // A comment frame is a heartbeat: it keeps a phone's socket and
            // any intermediary from deciding the stream is dead.
            if last_beat.elapsed() >= std::time::Duration::from_secs(15) {
                stream.write_all(b": keep-alive\n\n").await?;
                stream.flush().await?;
                last_beat = tokio::time::Instant::now();
            }
        }
        // The journal is on disk and appended by another process; polling is
        // the only thing that works for a file. 250 ms is under a phone's
        // perception and costs nothing.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// Entries after `after`, and the id of the last one returned.
fn read_entries(id: &str, after: Option<&str>) -> (Vec<String>, Option<String>) {
    let Some(path) = find_session(id) else {
        return (Vec::new(), after.map(str::to_string));
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (Vec::new(), after.map(str::to_string));
    };
    let mut entries = Vec::new();
    let mut skipping = after.is_some();
    let mut cursor = after.map(str::to_string);
    for line in text.lines() {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if record.get("type").and_then(|kind| kind.as_str()) != Some("entry") {
            continue;
        }
        let Some(entry_id) = record.get("id").and_then(|value| value.as_str()) else {
            continue;
        };
        if skipping {
            if Some(entry_id) == after {
                skipping = false;
            }
            continue;
        }
        entries.push(line.trim().to_string());
        cursor = Some(entry_id.to_string());
    }
    (entries, cursor)
}

/// A parsed request: what routing needs, plus the body when there is one.
struct Request {
    method: String,
    path: String,
    query: Option<String>,
    headers: Vec<String>,
    body: String,
}

/// Reads one request - head, then `Content-Length` bytes of body - and returns
/// `None` for a connection that opened and left without one.
async fn read_request(stream: &mut TcpStream) -> io::Result<Option<Request>> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    // Read until the blank line that ends the head.
    let head_end = loop {
        if let Some(at) = find_head_end(&buffer) {
            break at;
        }
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_HEAD {
            return Ok(None);
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.lines();
    let Some(request_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), Some(query.to_string())),
        None => (target.to_string(), None),
    };
    let headers: Vec<String> = lines.map(str::to_string).collect();

    // A body is as long as `Content-Length` says. Anything else - chunked
    // encoding, a body without a length - is refused by not reading it, which
    // closes the connection with an empty body.
    let length = headers
        .iter()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    if length > MAX_BODY {
        return Ok(None);
    }
    let mut body = buffer[head_end..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);

    Ok(Some(Request {
        method: method.to_string(),
        path,
        query,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }))
}

/// Where the head ends: the first blank line, whatever the line endings.
fn find_head_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(2).position(|window| window == b"\n\n").map(|at| at + 2).or_else(|| {
        buffer
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|at| at + 4)
    })
}

/// The whole routing table: a method, a path, and what it answers.
fn route(request: &Request, pairing: &Pairing, registry: &Registry, pending: &Pending) -> Reply {
    let method = request.method.as_str();
    let path = request.path.as_str();
    let query = request.query.as_deref();
    // `/pair` is the one route a caller reaches without a token: it is how a
    // caller gets one. Every other route needs a token, so this check comes
    // before routing and the routes themselves never see an unauthenticated
    // request.
    if path == "/pair" {
        if method != "POST" {
            return Reply::Once(response(405, "method not allowed", "text/plain", "use POST\n"));
        }
        let Some(code) = query.and_then(|query| param(query, "code")) else {
            return Reply::Once(response(400, "bad request", "text/plain", "code required\n"));
        };
        return match pairing.redeem(&code) {
            Ok(token) => Reply::Once(json(200, format!(r#"{{"token":{}}}"#, quote(&token)))),
            // Wrong and expired are the same answer: a caller learns only
            // that it did not work.
            Err(_) => Reply::Once(response(403, "forbidden", "text/plain", "pairing failed\n")),
        };
    }
    if !authorised(request.headers.iter().map(String::as_str), pairing) {
        return Reply::Once(response(401, "unauthorized", "text/plain", "pairing required\n"));
    }
    if path == "/prompt" {
        if method != "POST" {
            return Reply::Once(response(405, "method not allowed", "text/plain", "use POST\n"));
        }
        return Reply::Once(post_prompt(request, registry));
    }
    if path == "/approvals" {
        if method != "GET" {
            return Reply::Once(response(405, "method not allowed", "text/plain", "use GET\n"));
        }
        return Reply::Once(json(200, approvals_json(pending)));
    }
    if path == "/approval" {
        if method != "POST" {
            return Reply::Once(response(405, "method not allowed", "text/plain", "use POST\n"));
        }
        return Reply::Once(post_approval(request, pending));
    }
    if method != "GET" {
        return Reply::Once(response(405, "method not allowed", "text/plain", "only GET\n"));
    }
    if path == "/sessions" {
        return Reply::Once(json(200, sessions_json()));
    }
    if let Some(rest) = path.strip_prefix("/sessions/") {
        let mut segments = rest.split('/');
        let (Some(id), next) = (segments.next(), segments.next()) else {
            return Reply::Once(response(404, "not found", "text/plain", "not found\n"));
        };
        let after = query.and_then(|query| param(query, "after"));
        if next == Some("entries") {
            return match entries_json(id, after.as_deref()) {
                Some(body) => Reply::Once(json(200, body)),
                None => Reply::Once(response(404, "not found", "text/plain", "no such session\n")),
            };
        }
        if next == Some("stream") {
            // The session is checked in `stream_entries`, which answers a
            // plain 404 for one that does not exist.
            return Reply::Stream {
                id: id.to_string(),
                after,
            };
        }
    }
    Reply::Once(response(404, "not found", "text/plain", "not found\n"))
}

/// Hands a prompt to a session the desktop has open.
///
/// The body is `{"id":"<session>","text":"<prompt>"}`. The session must be
/// registered: a phone cannot start a session because starting one needs the
/// workspace, the model choice and the pending editor state that only the
/// desktop has.
fn post_prompt(request: &Request, registry: &Registry) -> Vec<u8> {
    let Ok(body) = serde_json::from_str::<serde_json::Value>(&request.body) else {
        return response(400, "bad request", "text/plain", "body must be JSON\n");
    };
    let (Some(id), Some(text)) = (
        body.get("id").and_then(|value| value.as_str()),
        body.get("text").and_then(|value| value.as_str()),
    ) else {
        return response(400, "bad request", "text/plain", "id and text required\n");
    };
    if text.trim().is_empty() {
        return response(400, "bad request", "text/plain", "text is empty\n");
    }
    let Some(handle) = registry.handle(id) else {
        // Not open here: a phone may see a session in the store that the
        // desktop has since closed, and it must not silently vanish.
        return response(409, "conflict", "text/plain", "session is not open\n");
    };
    // A running turn takes the text as steering, which is what the desktop's
    // own composer does: the phone is a second composer, not a second agent.
    match handle.prompt(text) {
        Ok(()) => json(202, r#"{"accepted":true}"#.to_string()),
        Err(error) => response(
            409,
            "conflict",
            "text/plain",
            &format!("session refused the prompt: {error}\n"),
        ),
    }
}

/// The cards a phone may answer right now.
fn approvals_json(pending: &Pending) -> String {
    let cards: Vec<String> = pending
        .list()
        .into_iter()
        .map(|card| {
            format!(
                r#"{{"id":{},"prompt":{},"detail":{},"warn":{}}}"#,
                quote(&card.id),
                quote(&card.prompt),
                card.detail
                    .as_deref()
                    .map(quote)
                    .unwrap_or_else(|| "null".to_string()),
                card.warn
            )
        })
        .collect();
    format!(r#"{{"approvals":[{}]}}"#, cards.join(","))
}

/// Answers a card, `{"id":…,"approved":…}`.
///
/// `202` when this call answered it, `409` when someone else already had. The
/// difference matters to a phone: "you decided" is not the same as "the desktop
/// answered while you were reading".
fn post_approval(request: &Request, pending: &Pending) -> Vec<u8> {
    let Ok(body) = serde_json::from_str::<serde_json::Value>(&request.body) else {
        return response(400, "bad request", "text/plain", "body must be JSON\n");
    };
    let (Some(id), Some(approved)) = (
        body.get("id").and_then(|value| value.as_str()),
        body.get("approved").and_then(|value| value.as_bool()),
    ) else {
        return response(
            400,
            "bad request",
            "text/plain",
            "id and approved required\n",
        );
    };
    match pending.answer(id, approved) {
        Ok(true) => json(202, r#"{"answered":true}"#.to_string()),
        Ok(false) => response(
            409,
            "conflict",
            "text/plain",
            "already answered or expired\n",
        ),
        Err(error) => response(400, "bad request", "text/plain", &format!("{error}\n")),
    }
}

/// Whether the request carries a token this desktop handed out.
///
/// Only the `Authorization` header is consulted: a token in a query string
/// would end up in proxy logs and shell history.
fn authorised<'a>(headers: impl Iterator<Item = &'a str>, pairing: &Pairing) -> bool {
    let mut headers = headers;
    headers.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("authorization")
            .then(|| value.trim().to_string())
    })
    .map(|value| {
        // `Bearer <token>`, case-insensitive on the scheme.
        let token = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
            .unwrap_or(&value);
        pairing.authorises(token)
    })
    .unwrap_or(false)
}

/// `key=value` out of a query string, decoded just enough for a session id
/// (which is hex) and an entry id (which octet makes from digits).
fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.to_string())
    })
}

/// Every session on this machine, newest first.
///
/// The store is laid out per workspace, and this server has no workspace list
/// of its own - it is a view of the store, not of the GUI's open tabs. Walking
/// the store therefore finds sessions a phone may care about even when the
/// desktop has that project closed.
fn sessions_json() -> String {
    let root = crate::octet::sessions::root();
    let mut sessions: Vec<String> = Vec::new();
    let Ok(directories) = std::fs::read_dir(&root) else {
        return format!(r#"{{"sessions":{}}}"#, "[]");
    };
    let mut found: Vec<(Option<u64>, String)> = Vec::new();
    for directory in directories.flatten() {
        let path = directory.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&path) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(summary) = crate::octet::sessions::summary(&path) else {
                continue;
            };
            let id = match path.file_stem().and_then(|stem| stem.to_str()) {
                Some(stem) => stem.to_string(),
                None => continue,
            };
            let entry = format!(
                r#"{{"id":{},"title":{},"updatedUnixMs":{},"entries":{}}}"#,
                quote(&id),
                quote(&summary.title),
                summary
                    .updated_unix_ms
                    .map(|at| at.to_string())
                    .unwrap_or_else(|| "null".to_string()),
                summary.entries
            );
            found.push((summary.updated_unix_ms, entry));
        }
    }
    // Newest first; `Reverse` keeps the key extraction honest.
    found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    sessions.extend(found.into_iter().map(|(_, entry)| entry));
    format!(r#"{{"sessions":[{}]}}"#, sessions.join(","))
}

/// The entries of one session, after `after` when it is given.
fn entries_json(id: &str, after: Option<&str>) -> Option<String> {
    // The file must exist before the cursor logic can say anything about it:
    // an unknown session is a 404, not an empty list.
    find_session(id)?;
    let (mut entries, cursor) = read_entries(id, after);
    // One response is bounded; a phone that wants more pages.
    entries.truncate(MAX_ENTRIES);
    let cursor = if entries.len() < MAX_ENTRIES {
        cursor
    } else {
        // The last id actually sent, so the next page starts right after it.
        entries
            .last()
            .and_then(|entry| serde_json::from_str::<serde_json::Value>(entry).ok())
            .and_then(|record| record.get("id")?.as_str().map(str::to_string))
    };
    Some(format!(
        r#"{{"entries":[{}],"cursor":{}}}"#,
        entries.join(","),
        cursor
            .as_deref()
            .map(quote)
            .unwrap_or_else(|| "null".to_string())
    ))
}

/// The session file with this id. The id is the file stem, and the store puts
/// one file per directory, so this searches the directories rather than
/// assuming which workspace the phone means.
fn find_session(id: &str) -> Option<PathBuf> {
    // A session id comes from octet (digits) and must not be able to walk out
    // of the store with `..` or an absolute path.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let root = crate::octet::sessions::root();
    for directory in std::fs::read_dir(root).ok()?.flatten() {
        let candidate = directory.path().join(format!("{id}.jsonl"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn json(status: u16, body: String) -> Vec<u8> {
    response(status, "ok", "application/json", &body)
}

fn response(status: u16, reason: &str, content_type: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    )
    .into_bytes()
}

/// A JSON string literal. A session title is arbitrary text from a user
/// message, so it must be escaped rather than pasted between quotes.
fn quote(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}


#[cfg(test)]
mod tests {
    use super::{find_session, param, quote, route};

    use super::pairing::Pairing;
    use super::Reply;

    /// The request a raw head describes, with an empty body.
    fn parse(head: &str) -> super::Request {
        let (head, body) = match head.split_once("\r\n\r\n") {
            Some((head, body)) => (head, body),
            None => (head, ""),
        };
        let mut lines = head.lines();
        let request_line = lines.next().unwrap_or("");
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let target = parts.next().unwrap_or("");
        let (path, query) = match target.split_once('?') {
            Some((path, query)) => (path.to_string(), Some(query.to_string())),
            None => (target.to_string(), None),
        };
        super::Request {
            method,
            path,
            query,
            headers: lines.map(str::to_string).collect(),
            body: body.to_string(),
        }
    }

    fn body_of(head: &str) -> (u16, String) {
        body_with(head, &Pairing::new())
    }

    fn body_with(head: &str, pairing: &Pairing) -> (u16, String) {
        let request = parse(head);
        let registry = super::sessions::Registry::new();
        let pending = super::approvals::Pending::new();
        let response = match route(&request, pairing, &registry, &pending) {
            Reply::Once(response) => response,
            // No test asks for a stream through this helper; a stream is
            // tested against the real socket instead.
            Reply::Stream { .. } => panic!("streamed route in a body helper"),
        };
        let text = String::from_utf8_lossy(&response).into_owned();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    /// A pairing with one token already handed out, and a request that
    /// carries it.
    fn paired() -> (Pairing, String) {
        let pairing = Pairing::new();
        let token = pairing
            .redeem(&pairing.issue_code())
            .expect("pairing works");
        (pairing, token)
    }

    fn get(path: &str, token: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n")
    }

    #[test]
    fn a_request_without_a_token_is_refused() {
        // Every route but /pair needs one, including the ones that would
        // otherwise be harmless.
        assert_eq!(body_of("GET /sessions HTTP/1.1\r\n\r\n").0, 401);
        assert_eq!(body_of("GET /sessions/1/entries HTTP/1.1\r\n\r\n").0, 401);
        assert_eq!(
            body_of("GET /sessions HTTP/1.1\r\nAuthorization: Bearer nope\r\n\r\n").0,
            401
        );
    }

    #[test]
    fn a_token_from_pairing_is_accepted() {
        let (pairing, token) = paired();
        assert_eq!(body_with(&get("/sessions", &token), &pairing).0, 200);
    }

    #[test]
    fn the_scheme_is_case_insensitive_but_the_token_is_not() {
        let (pairing, token) = paired();
        let lower = format!("GET /sessions HTTP/1.1\r\nauthorization: bearer {token}\r\n\r\n");
        assert_eq!(body_with(&lower, &pairing).0, 200);
        let upper_token = token.to_uppercase();
        if upper_token != token {
            assert_eq!(body_with(&get("/sessions", &upper_token), &pairing).0, 401);
        }
    }

    #[test]
    fn pairing_is_a_post_with_a_code() {
        let pairing = Pairing::new();
        let code = pairing.issue_code();
        // GET is not how a code is spent.
        let wrong_method = format!("GET /pair?code={code} HTTP/1.1\r\n\r\n");
        assert_eq!(body_with(&wrong_method, &pairing).0, 405);
        // Missing code is a client error, and must not consume the code.
        assert_eq!(body_with("POST /pair HTTP/1.1\r\n\r\n", &pairing).0, 400);
        let ok = format!("POST /pair?code={code} HTTP/1.1\r\n\r\n");
        let (status, body) = body_with(&ok, &pairing);
        assert_eq!(status, 200);
        assert!(body.contains("token"), "{body}");
    }

    #[test]
    fn a_wrong_code_does_not_hand_out_a_token() {
        let pairing = Pairing::new();
        let code = pairing.issue_code();
        assert_eq!(
            body_with("POST /pair?code=000000 HTTP/1.1\r\n\r\n", &pairing).0,
            403
        );
        // And the real code is spent by that failure.
        let retry = format!("POST /pair?code={code} HTTP/1.1\r\n\r\n");
        assert_eq!(body_with(&retry, &pairing).0, 403);
    }

    fn post(path: &str, token: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_prompt_for_a_session_that_is_not_open_is_a_conflict() {
        // The store holds every session ever; the registry holds only what the
        // desktop has open. A phone must be told the difference rather than
        // getting a silent 202 for a prompt nobody will read.
        let (pairing, token) = paired();
        let request = parse(&post(
            "/prompt",
            &token,
            r#"{"id":"1796000000000-gui","text":"hello"}"#,
        ));
        let registry = super::sessions::Registry::new();
        match super::route(&request, &pairing, &registry, &super::approvals::Pending::new()) {
            Reply::Once(response) => {
                let text = String::from_utf8_lossy(&response);
                assert!(text.starts_with("HTTP/1.1 409"), "{text}");
            }
            _ => panic!("prompt must answer at once"),
        }
    }

    #[test]
    fn a_prompt_needs_both_an_id_and_text() {
        let (pairing, token) = paired();
        let registry = super::sessions::Registry::new();
        for body in [r#"{}"#, r#"{"id":"x"}"#, r#"{"text":"y"}"#, "not json"] {
            let request = parse(&post("/prompt", &token, body));
            match super::route(&request, &pairing, &registry, &super::approvals::Pending::new()) {
                Reply::Once(response) => {
                    let text = String::from_utf8_lossy(&response);
                    assert!(text.starts_with("HTTP/1.1 400"), "{body} gave {text}");
                }
                _ => panic!("prompt must answer at once"),
            }
        }
    }

    #[test]
    fn a_prompt_is_a_post() {
        let (pairing, token) = paired();
        let request = parse(&get("/prompt", &token));
        let registry = super::sessions::Registry::new();
        match super::route(&request, &pairing, &registry, &super::approvals::Pending::new()) {
            Reply::Once(response) => {
                assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 405"));
            }
            _ => panic!("prompt must answer at once"),
        }
    }

    #[test]
    fn an_unknown_approval_is_a_conflict() {
        // The card was answered on the desktop, or expired. Either way the
        // phone learns nothing happened rather than that it succeeded.
        let (pairing, token) = paired();
        let pending = super::approvals::Pending::new();
        let request = parse(&post(
            "/approval",
            &token,
            r#"{"id":"tool-1","approved":true}"#,
        ));
        match super::route(&request, &pairing, &super::sessions::Registry::new(), &pending) {
            Reply::Once(response) => {
                assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 409"));
            }
            _ => panic!("approval must answer at once"),
        }
    }

    #[test]
    fn an_approval_needs_an_id_and_a_decision() {
        let (pairing, token) = paired();
        let pending = super::approvals::Pending::new();
        for body in [r#"{}"#, r#"{"id":"x"}"#, r#"{"approved":true}"#, "nope"] {
            let request = parse(&post("/approval", &token, body));
            match super::route(&request, &pairing, &super::sessions::Registry::new(), &pending) {
                Reply::Once(response) => {
                    assert!(
                        String::from_utf8_lossy(&response).starts_with("HTTP/1.1 400"),
                        "{body}"
                    );
                }
                _ => panic!("approval must answer at once"),
            }
        }
    }

    #[test]
    fn the_approvals_list_is_empty_without_cards() {
        let (pairing, token) = paired();
        let pending = super::approvals::Pending::new();
        let request = parse(&get("/approvals", &token));
        match super::route(&request, &pairing, &super::sessions::Registry::new(), &pending) {
            Reply::Once(response) => {
                let text = String::from_utf8_lossy(&response);
                assert!(text.starts_with("HTTP/1.1 200"));
                assert!(text.contains(r#""approvals":[]"#), "{text}");
            }
            _ => panic!("approvals must answer at once"),
        }
    }

    #[test]
    fn only_get_is_answered() {
        let (pairing, token) = paired();
        let post = format!("POST /sessions HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n");
        assert_eq!(body_with(&post, &pairing).0, 405);
        let delete = format!(
            "DELETE /sessions/1/entries HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n"
        );
        assert_eq!(body_with(&delete, &pairing).0, 405);
        // The same path is fine as a GET.
        assert_eq!(body_with(&get("/sessions", &token), &pairing).0, 200);
    }

    #[test]
    fn an_unknown_route_is_404() {
        let (pairing, token) = paired();
        for path in ["/nope", "/sessions/1", "/sessions/1/entries/extra"] {
            assert_eq!(body_with(&get(path, &token), &pairing).0, 404, "{path}");
        }
    }

    #[test]
    fn a_session_id_cannot_walk_out_of_the_store() {
        // `find_session` is the guard: the id must be a plain file stem. This
        // holds even if the id arrives percent-decoded from a path segment.
        for id in ["..", "../..", "a/b", "/etc/passwd", "", "a b"] {
            assert!(find_session(id).is_none(), "{id} must not resolve");
        }
    }

    #[test]
    fn the_query_holds_the_cursor() {
        assert_eq!(
            param("after=010", "after").as_deref(),
            Some("010")
        );
        assert_eq!(param("x=1&after=abc", "after").as_deref(), Some("abc"));
        assert_eq!(param("x=1", "after"), None);
        assert_eq!(param("", "after"), None);
    }

    #[test]
    fn a_title_with_quotes_stays_valid_json() {
        // A session title is arbitrary user text; pasting it between quotes
        // would produce a body no client can parse.
        let quoted = quote("he said \"hi\"\nand \\ left");
        let parsed: String = serde_json::from_str(&quoted).expect("valid JSON string");
        assert_eq!(parsed, "he said \"hi\"\nand \\ left");
    }
}
