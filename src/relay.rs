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

pub mod pairing;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use pairing::Pairing;

/// The largest request head this will read. A request here is a method, a
/// path and a few headers - anything larger is not a request from our phone.
const MAX_HEAD: usize = 8 * 1024;

/// Most entries one response carries. A phone that asks for more pages; this
/// keeps a single response from holding a long session's whole history.
const MAX_ENTRIES: usize = 500;

/// Starts the listener with a pairing state the caller keeps a handle to, so
/// the desktop can issue codes and count paired devices.
///
/// `port` of 0 asks the OS for a free one.
pub async fn serve_with(port: u16, pairing: Arc<Pairing>) -> io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let bound = listener.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let pairing = Arc::clone(&pairing);
                    tokio::spawn(async move {
                        // A phone that hangs up mid-request is ordinary, not an
                        // error worth reporting: the next one reconnects.
                        let _ = handle(stream, &pairing).await;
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
async fn handle(mut stream: TcpStream, pairing: &Pairing) -> io::Result<()> {
    let head = read_head(&mut stream).await?;
    let Some(head) = head else {
        return Ok(());
    };
    let response = route(&head, pairing);
    stream.write_all(&response).await?;
    stream.flush().await
}

/// Reads until the blank line that ends the request head, or until the peer
/// stops. Returns `None` for an empty request (a probe that opened and left).
async fn read_head(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buffer.len() > MAX_HEAD {
            // Not a request this server will ever understand.
            return Ok(None);
        }
    }
    Ok(Some(String::from_utf8_lossy(&buffer).into_owned()))
}

/// The whole routing table: a method, a path, and what it answers.
fn route(head: &str, pairing: &Pairing) -> Vec<u8> {
    let mut lines = head.lines();
    let Some(request_line) = lines.next() else {
        return response(400, "bad request", "text/plain", "bad request\n");
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return response(400, "bad request", "text/plain", "bad request\n");
    };
    // A query string is part of the target; the path is what routes.
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    // `/pair` is the one route a caller reaches without a token: it is how a
    // caller gets one. Every other route needs a token, so this check comes
    // before routing and the routes themselves never see an unauthenticated
    // request.
    if path == "/pair" {
        if method != "POST" {
            return response(405, "method not allowed", "text/plain", "use POST\n");
        }
        let Some(code) = query.and_then(|query| param(query, "code")) else {
            return response(400, "bad request", "text/plain", "code required\n");
        };
        return match pairing.redeem(&code) {
            Ok(token) => json(200, format!(r#"{{"token":{}}}"#, quote(&token))),
            // Wrong and expired are the same answer: a caller learns only
            // that it did not work.
            Err(_) => response(403, "forbidden", "text/plain", "pairing failed\n"),
        };
    }
    if !authorised(lines, pairing) {
        return response(401, "unauthorized", "text/plain", "pairing required\n");
    }
    if method != "GET" {
        return response(405, "method not allowed", "text/plain", "only GET\n");
    }
    if path == "/sessions" {
        return json(200, sessions_json());
    }
    if let Some(rest) = path.strip_prefix("/sessions/") {
        let mut segments = rest.split('/');
        let (Some(id), next) = (segments.next(), segments.next()) else {
            return response(404, "not found", "text/plain", "not found\n");
        };
        if next == Some("entries") {
            let after = query.and_then(|query| param(query, "after"));
            return match entries_json(id, after.as_deref()) {
                Some(body) => json(200, body),
                None => response(404, "not found", "text/plain", "no such session\n"),
            };
        }
    }
    response(404, "not found", "text/plain", "not found\n")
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
    let path = find_session(id)?;
    let text = std::fs::read_to_string(&path).ok()?;
    let mut entries: Vec<String> = Vec::new();
    let mut skipping = after.is_some();
    let mut cursor: Option<String> = after.map(str::to_string);
    for line in text.lines() {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            // A torn final line is expected after a crash; octet drops it too.
            continue;
        };
        if record.get("type").and_then(|kind| kind.as_str()) != Some("entry") {
            continue;
        }
        let Some(entry_id) = record.get("id").and_then(|value| value.as_str()) else {
            continue;
        };
        if skipping {
            if Some(entry_id) == cursor.as_deref() {
                // Everything from here on is new to the caller.
                skipping = false;
            }
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            break;
        }
        entries.push(line.trim().to_string());
        cursor = Some(entry_id.to_string());
    }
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

    fn body_of(head: &str) -> (u16, String) {
        body_with(head, &Pairing::new())
    }

    fn body_with(head: &str, pairing: &Pairing) -> (u16, String) {
        let response = route(head, pairing);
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
