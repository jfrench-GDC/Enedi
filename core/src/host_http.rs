//! Native HTTP host for join links, LAN bind, table streaming, shop and
//! social sync.
//!
//! Join URLs, the `dm_token` cookie, `/api/state` revision headers and
//! `/api/stream` stay the contracts `engine/dmcore/serve.py` already uses.
//! Shop and social-sync routes keep the Node bodies and signed request
//! contracts. Secrets stay out of logs.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::platform::{self, b64_decode, b64_encode, verify_object_url};
use crate::table_host::{
    bind_host, cookie_token, if_none_match, join_links, join_url, revision_headers, stream_event,
    token_role,
};

#[derive(Clone)]
pub struct HostConfig {
    pub lan: bool,
    pub port: u16,
    pub public_url: String,
    pub token: String,
    pub guest_token: String,
    pub signing_secret: String,
    pub issuer: String,
    pub revision: i64,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            lan: false,
            port: 8000,
            public_url: String::new(),
            token: "host-token".into(),
            guest_token: String::new(),
            signing_secret: "enedi-local-signing-secret".into(),
            issuer: "https://auth.test".into(),
            revision: 1,
        }
    }
}

pub struct Host {
    pub config: HostConfig,
    pub platform_state: Value,
}

impl Host {
    pub fn new(config: HostConfig) -> Self {
        Self {
            config,
            platform_state: json!({}),
        }
    }
}

pub fn listen(host: &str, port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((host, port))
}

pub fn serve(listener: TcpListener, host: Arc<Mutex<Host>>) -> std::io::Result<()> {
    for stream in listener.incoming() {
        let stream = stream?;
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            let _ = handle_client(stream, host);
        });
    }
    Ok(())
}

pub fn handle_client(mut stream: TcpStream, host: Arc<Mutex<Host>>) -> std::io::Result<()> {
    let request = read_request(&mut stream)?;
    let response = {
        let mut host = host.lock().unwrap_or_else(|err| err.into_inner());
        dispatch(&mut host, &request)
    };
    write_response(&mut stream, &response)
}

struct HttpRequest {
    method: String,
    path: String,
    query: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_700_000_000)
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<HttpRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 1_000_000 {
            break;
        }
    }
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (target.to_string(), String::new()),
    };
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(100 * 1024 * 1024);
    let mut body = buf[header_end..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(length);
    Ok(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn write_response(stream: &mut TcpStream, response: &HttpResponse) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        _ => "Error",
    };
    let mut out = format!("HTTP/1.1 {} {}\r\n", response.status, reason);
    for (name, value) in &response.headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str(&format!("Content-Length: {}\r\n\r\n", response.body.len()));
    stream.write_all(out.as_bytes())?;
    stream.write_all(&response.body)?;
    Ok(())
}

fn dispatch(host: &mut Host, request: &HttpRequest) -> HttpResponse {
    if request.path == "/join" {
        return join(host, request);
    }
    if request.path == "/api/state" {
        return state(host, request);
    }
    if request.path == "/api/stream" {
        return stream(host, request);
    }
    if request.path == "/api/join" {
        return json_response(
            200,
            json!({
                "join_url": join_url(
                    &host.config.public_url,
                    &format!("127.0.0.1:{}", host.config.port),
                    host.config.port,
                    &host.config.token,
                    &host.config.guest_token,
                    &crate::table_host::lan_ips(),
                ),
                "links": join_links(
                    &host.config.public_url,
                    host.config.port,
                    &host.config.token,
                    &host.config.guest_token,
                    host.config.lan,
                    &crate::table_host::lan_ips(),
                ),
                "bind": bind_host(host.config.lan),
            }),
            vec![],
        );
    }
    if request.path.starts_with("/object/") {
        return object(host, request);
    }
    if request.path == "/socialsync" || request.path == "/" && request.method == "POST" {
        return social(host, request);
    }
    if is_shop_route(&request.path) {
        return shop(host, request);
    }
    text(404, "Not found.")
}

fn is_shop_route(path: &str) -> bool {
    matches!(
        path,
        "/submit/start"
            | "/submit/finish"
            | "/submit/withdraw"
            | "/download"
            | "/covers"
            | "/admin/review"
            | "/admin/recheck"
            | "/install"
            | "/shop/submit/start"
            | "/shop/submit/finish"
            | "/shop/submit/withdraw"
            | "/shop/download"
            | "/shop/covers"
            | "/shop/admin/review"
            | "/shop/admin/recheck"
            | "/shop/install"
    )
}

fn shop_route(path: &str) -> &str {
    path.strip_prefix("/shop").unwrap_or(path)
}

fn supplied_token(request: &HttpRequest) -> &str {
    if let Some(query) = query_value(&request.query, "k") {
        return query;
    }
    request
        .headers
        .get("cookie")
        .map(|cookie| cookie_token(cookie))
        .unwrap_or("")
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((key, value)) = pair.split_once('=') {
            if key == name {
                return Some(value);
            }
        }
    }
    None
}

fn authorised(host: &Host, request: &HttpRequest) -> bool {
    token_role(
        supplied_token(request),
        &host.config.token,
        &host.config.guest_token,
    )
    .is_some()
}

fn join(host: &Host, request: &HttpRequest) -> HttpResponse {
    let Some(role) = token_role(
        supplied_token(request),
        &host.config.token,
        &host.config.guest_token,
    ) else {
        return text(403, "Open the tokenised URL printed by the server.");
    };
    let cookie = if role == "guest" && !host.config.guest_token.is_empty() {
        &host.config.guest_token
    } else {
        &host.config.token
    };
    HttpResponse {
        status: 200,
        headers: vec![
            ("Content-Type".into(), "text/html; charset=utf-8".into()),
            (
                "Set-Cookie".into(),
                format!("dm_token={cookie}; HttpOnly; Path=/; SameSite=Lax"),
            ),
        ],
        body: b"Joined the table.".to_vec(),
    }
}

fn state(host: &Host, request: &HttpRequest) -> HttpResponse {
    if !authorised(host, request) {
        return json_response(403, json!({"error": "unauthorized"}), vec![]);
    }
    let headers = revision_headers(host.config.revision);
    let extra = vec![
        (
            "ETag".into(),
            headers["ETag"].as_str().unwrap_or("\"1\"").to_string(),
        ),
        (
            "X-State-Revision".into(),
            headers["X-State-Revision"]
                .as_str()
                .unwrap_or("1")
                .to_string(),
        ),
    ];
    let inm = request
        .headers
        .get("if-none-match")
        .map(String::as_str)
        .unwrap_or("");
    if if_none_match(inm, host.config.revision) {
        return HttpResponse {
            status: 304,
            headers: extra,
            body: Vec::new(),
        };
    }
    json_response(
        200,
        json!({
            "state_revision": host.config.revision,
            "join_url": join_url(
                &host.config.public_url,
                &format!("127.0.0.1:{}", host.config.port),
                host.config.port,
                &host.config.token,
                &host.config.guest_token,
                &crate::table_host::lan_ips(),
            ),
        }),
        extra,
    )
}

fn stream(host: &Host, request: &HttpRequest) -> HttpResponse {
    if !authorised(host, request) {
        return json_response(403, json!({"error": "unauthorized"}), vec![]);
    }
    HttpResponse {
        status: 200,
        headers: vec![
            ("Content-Type".into(), "text/event-stream".into()),
            ("Cache-Control".into(), "no-cache".into()),
        ],
        body: stream_event(host.config.revision).into_bytes(),
    }
}

fn providers(host: &Host) -> Value {
    json!({
        "signing_secret": host.config.signing_secret,
        "issuer": host.config.issuer,
    })
}

fn shop(host: &mut Host, request: &HttpRequest) -> HttpResponse {
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(json!({}));
    let mut headers = serde_json::Map::new();
    if let Some(auth) = request.headers.get("authorization") {
        headers.insert("authorization".into(), json!(auth));
    }
    let reply = platform::platform_service(
        &json!({
            "op": "shop",
            "route": shop_route(&request.path),
            "method": request.method,
            "now": now_secs(),
            "headers": headers,
            "body": body,
            "state": host.platform_state,
            "providers": providers(host),
        })
        .to_string(),
    );
    platform_reply(host, reply, true)
}

fn social(host: &mut Host, request: &HttpRequest) -> HttpResponse {
    if request.method != "POST" {
        return json_response(405, json!({"error": "POST only"}), vec![]);
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(json!({}));
    let mut headers = serde_json::Map::new();
    if let Some(auth) = request.headers.get("authorization") {
        headers.insert("authorization".into(), json!(auth));
    }
    if let Some(trigger) = request.headers.get("x-neon-trigger-invocation-id") {
        headers.insert("x-neon-trigger-invocation-id".into(), json!(trigger));
    }
    let reply = platform::platform_service(
        &json!({
            "op": "sync",
            "method": "POST",
            "now": now_secs(),
            "headers": headers,
            "body": body,
            "state": host.platform_state,
            "providers": providers(host),
        })
        .to_string(),
    );
    platform_reply(host, reply, false)
}

fn platform_reply(host: &mut Host, reply: Result<String, String>, shop: bool) -> HttpResponse {
    let Ok(raw) = reply else {
        return json_response(
            500,
            json!({"error": "The host could not run that."}),
            vec![],
        );
    };
    let value: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    if let Some(state) = value.get("state") {
        host.platform_state = state.clone();
    }
    let status = value.get("status").and_then(Value::as_u64).unwrap_or(500) as u16;
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        let mut result = value.get("result").cloned().unwrap_or(json!({}));
        rewrite_object_urls(&mut result, host.config.port);
        json_response(status, result, vec![])
    } else if shop {
        json_response(
            status,
            json!({"error": value.get("error").and_then(Value::as_str).unwrap_or("The store refused that")}),
            vec![],
        )
    } else {
        json_response(
            status,
            json!({
                "error": value.get("error").and_then(Value::as_str).unwrap_or("unauthorized"),
                "reason": value.get("reason").cloned().unwrap_or(json!("")),
            }),
            vec![],
        )
    }
}

fn rewrite_object_urls(value: &mut Value, port: u16) {
    match value {
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("https://packages.test/") {
                *text = format!("http://127.0.0.1:{port}/object/{rest}");
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_object_urls(item, port);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                rewrite_object_urls(child, port);
            }
        }
        _ => {}
    }
}

fn object(host: &mut Host, request: &HttpRequest) -> HttpResponse {
    let key = request.path.trim_start_matches("/object/");
    let url = format!("https://packages.test/{key}?{}", request.query);
    if verify_object_url(host.config.signing_secret.as_bytes(), &url, now_secs()).is_err() {
        return json_response(
            403,
            json!({"error": "The download link is unsigned."}),
            vec![],
        );
    }
    if request.method == "PUT" || request.method == "POST" {
        let reply = platform::platform_service(
            &json!({
                "op": "shop",
                "route": "/upload",
                "method": "PUT",
                "now": now_secs(),
                "state": host.platform_state,
                "providers": providers(host),
                "body": {"key": key, "bytes_b64": b64_encode(&request.body)},
            })
            .to_string(),
        );
        return platform_reply(host, reply, true);
    }
    if request.method != "GET" {
        return text(405, "GET or PUT only.");
    }
    let stored = host
        .platform_state
        .get("objects")
        .and_then(|objects| objects.get(key))
        .and_then(Value::as_str)
        .and_then(b64_decode);
    match stored {
        Some(bytes) => HttpResponse {
            status: 200,
            headers: vec![("Content-Type".into(), "application/zip".into())],
            body: bytes,
        },
        None => json_response(404, json!({"error": "Not available."}), vec![]),
    }
}

fn json_response(status: u16, body: Value, mut headers: Vec<(String, String)>) -> HttpResponse {
    headers.push((
        "Content-Type".into(),
        "application/json; charset=utf-8".into(),
    ));
    HttpResponse {
        status,
        headers,
        body: body.to_string().into_bytes(),
    }
}

fn text(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: vec![("Content-Type".into(), "text/plain; charset=utf-8".into())],
        body: body.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::sign_token;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::thread;
    use std::time::Duration;

    fn start(config: HostConfig) -> (u16, Arc<Mutex<Host>>) {
        let listener = listen(bind_host(config.lan), 0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut config = config;
        config.port = port;
        let host = Arc::new(Mutex::new(Host::new(config)));
        let serve_host = Arc::clone(&host);
        thread::spawn(move || {
            let _ = serve(listener, serve_host);
        });
        thread::sleep(Duration::from_millis(20));
        (port, host)
    }

    fn call(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        buf
    }

    #[test]
    fn join_sets_the_table_cookie_and_stream_reports_the_revision() {
        let (port, _) = start(HostConfig {
            token: "host-token".into(),
            guest_token: "guest-token".into(),
            lan: true,
            ..HostConfig::default()
        });
        let joined = call(
            port,
            "GET /join?k=guest-token HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        assert!(joined.contains("Set-Cookie: dm_token=guest-token"));
        assert!(!joined.contains("host-token"));
        let denied = call(port, "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(denied.contains("403"));
        let state = call(
            port,
            "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: dm_token=guest-token\r\n\r\n",
        );
        assert!(state.contains("X-State-Revision: 1"));
        assert!(state.contains("ETag: \"1\""));
        let unchanged = call(
            port,
            "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: dm_token=guest-token\r\nIf-None-Match: \"1\"\r\n\r\n",
        );
        assert!(unchanged.contains("304"));
        let stream = call(
            port,
            "GET /api/stream HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: dm_token=guest-token\r\n\r\n",
        );
        assert!(stream.contains("text/event-stream"));
        assert!(stream.contains("\"state_revision\":1"));
        assert!(!stream.contains("host-token"));
    }

    #[test]
    fn unsigned_shop_and_object_writes_store_nothing() {
        let (port, host) = start(HostConfig::default());
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "accounts": {
                    "seller-1": {
                        "name": "Ada",
                        "email_verified": true,
                        "banned": false,
                        "admin": false
                    }
                }
            });
        }
        let unsigned = call(
            port,
            "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(unsigned.contains("401"));
        let put = call(
            port,
            "PUT /object/submissions/seller-1/x/package.zip HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 4\r\n\r\nzip!",
        );
        assert!(put.contains("403"));
        let state = host.lock().unwrap().platform_state.clone();
        assert_eq!(
            state.get("submissions").cloned().unwrap_or(json!({})),
            json!({})
        );
        assert_eq!(
            state.get("objects").cloned().unwrap_or(json!({})),
            json!({})
        );

        let now = now_secs();
        let token = sign_token(
            b"enedi-local-signing-secret",
            "seller-1",
            "https://auth.test",
            now + 600,
        );
        let body = json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "title": "Fog chapel",
            "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
            "declarations": {"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true}
        })
        .to_string();
        let started = call(
            port,
            &format!(
                "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        assert!(started.contains("upload_url"), "{started}");
        assert!(started.contains("/object/"));
        assert!(!started.contains("enedi-local-signing-secret"));
    }
}
