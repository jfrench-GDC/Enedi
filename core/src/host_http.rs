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
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::platform::blobs::{content_type, Blobs};
use crate::platform::neon::CHANGED_ELSEWHERE;
use crate::platform::objects::ObjectStore;
use crate::platform::{self, b64_decode, b64_encode, verify_object_url_for};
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
    pub jwks_url: String,
    pub live: bool,
    pub database_url: String,
    pub state_path: String,
    pub table_upstream: String,
    pub schedule_secret: String,
}

/// Default file for platform state when `DM_PLATFORM_STATE` is unset.
/// Windows often omits `HOME` and sets `USERPROFILE`. A missing home is an
/// error: the working directory is not a store.
pub fn default_platform_state_path(
    explicit: Option<&str>,
    home: Option<&str>,
    user_profile: Option<&str>,
) -> Result<String, String> {
    if let Some(path) = explicit.map(str::trim).filter(|path| !path.is_empty()) {
        return Ok(path.to_string());
    }
    let root = home
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .or_else(|| user_profile.map(str::trim).filter(|path| !path.is_empty()))
        .ok_or_else(|| {
            "DM_PLATFORM_STATE is unset and no home directory is available".to_string()
        })?;
    Ok(std::path::Path::new(root)
        .join(".enedi")
        .join("platform-host.json")
        .to_string_lossy()
        .into_owned())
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
            jwks_url: String::new(),
            live: false,
            database_url: String::new(),
            state_path: String::new(),
            table_upstream: String::new(),
            schedule_secret: String::new(),
        }
    }
}

pub struct Host {
    pub config: HostConfig,
    pub platform_state: Value,
    /// The state as this request last read it. Saving writes what differs.
    read_state: Option<Value>,
    writes: Arc<Mutex<()>>,
    owns_store: bool,
    store_readable: bool,
    db_loaded: bool,
}

impl Host {
    pub fn new(config: HostConfig) -> Self {
        let mut host = Self {
            config,
            platform_state: json!({}),
            read_state: None,
            writes: Arc::new(Mutex::new(())),
            owns_store: true,
            store_readable: true,
            db_loaded: true,
        };
        host.load_persisted();
        host
    }

    fn detached(&self) -> Self {
        Self {
            config: self.config.clone(),
            platform_state: self.platform_state.clone(),
            read_state: None,
            writes: Arc::clone(&self.writes),
            owns_store: false,
            store_readable: self.store_readable,
            db_loaded: self.db_loaded,
        }
    }

    fn can_write(&self) -> bool {
        let file_ok = self.config.state_path.is_empty() || self.store_readable;
        let db_ok = self.config.database_url.is_empty() || self.db_loaded;
        if !self.config.database_url.is_empty() && self.db_loaded {
            return true;
        }
        file_ok && db_ok
    }

    fn retry_database_load(&mut self) {
        if self.config.database_url.is_empty() || self.db_loaded {
            return;
        }
        let Ok(mut client) = crate::platform::neon::connect(&self.config.database_url) else {
            return;
        };
        let Ok(state) = crate::platform::neon::load_state(&mut client) else {
            return;
        };
        self.platform_state =
            crate::platform::neon::merge_loaded_state(&self.platform_state, &state);
        self.db_loaded = true;
    }

    fn load_persisted(&mut self) {
        let mut file_state = json!({});
        if !self.config.state_path.is_empty() {
            promote_recovered_snapshot(&self.config.state_path);
            // After promotion, load the newest readable snapshot. A leftover
            // .tmp must not outrank a newer live file if replace or delete failed.
            if let Some(path) = newest_readable_snapshot(&self.config.state_path) {
                if let Some(state) = read_state_file(&path) {
                    file_state = state;
                }
            } else if std::path::Path::new(&self.config.state_path).exists() {
                self.store_readable = false;
            } else if let Some(state) = read_state_file(&format!("{}.bak", self.config.state_path))
            {
                file_state = state;
            }
        }
        self.db_loaded = self.config.database_url.is_empty();
        if !self.config.database_url.is_empty() {
            if let Ok(mut client) = crate::platform::neon::connect(&self.config.database_url) {
                if let Ok(state) = crate::platform::neon::load_state(&mut client) {
                    self.platform_state =
                        crate::platform::neon::merge_loaded_state(&file_state, &state);
                    self.db_loaded = true;
                    return;
                }
            }
        }
        self.platform_state = file_state;
    }

    fn persist(&mut self, previous: &Value) -> Result<(), String> {
        if !self.owns_store {
            return Ok(());
        }
        if !self.config.database_url.is_empty() {
            self.retry_database_load();
            if !self.db_loaded {
                return Err("The host store is unavailable.".into());
            }
        }
        let file_written = self.persist_file()?;
        if !self.config.database_url.is_empty() {
            let mut client = match crate::platform::neon::connect(&self.config.database_url) {
                Ok(client) => client,
                Err(err) => {
                    if file_written {
                        self.recover_previous_file(previous);
                    }
                    return Err(err);
                }
            };
            let before = self.read_state.take();
            let before = before.as_ref().unwrap_or(previous);
            if let Err(err) =
                crate::platform::neon::save_state(&mut client, before, &self.platform_state)
            {
                if file_written {
                    self.recover_previous_file(previous);
                }
                return Err(err);
            }
            // The events are in their table now.
            if let Some(state) = self.platform_state.as_object_mut() {
                state.remove("events");
            }
        }
        if file_written {
            // Keep recovery .bak until the write is acknowledged. After that,
            // a backup stamped one second ahead must not outrank the live file.
            discard_recovery_backup(&self.config.state_path);
        }
        Ok(())
    }

    fn persist_file(&mut self) -> Result<bool, String> {
        if self.config.state_path.is_empty() {
            return Ok(false);
        }
        if !self.store_readable {
            if !self.config.database_url.is_empty() && self.db_loaded {
                return Ok(false);
            }
            return Err("The host store is unavailable.".into());
        }
        if let Some(parent) = std::path::Path::new(&self.config.state_path).parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let tmp = persist_temp_path(&self.config.state_path);
        if let Err(err) = std::fs::write(&tmp, self.platform_state.to_string()) {
            discard_failed_temp(&tmp, &self.config.state_path);
            return Err(err.to_string());
        }
        if let Err(err) = replace_state_file(&tmp, &self.config.state_path) {
            discard_failed_temp(&tmp, &self.config.state_path);
            return Err(err);
        }
        Ok(true)
    }

    fn restore_file(&mut self, previous: &Value) -> Result<(), String> {
        if self.config.state_path.is_empty() || !self.store_readable {
            return Ok(());
        }
        #[cfg(test)]
        if FAIL_FILE_RESTORE.with(|flag| flag.get()) {
            return Err("The host store is unavailable.".into());
        }
        let tmp = persist_temp_path(&self.config.state_path);
        std::fs::write(&tmp, previous.to_string()).map_err(|err| err.to_string())?;
        replace_state_file(&tmp, &self.config.state_path)?;
        discard_recovery_backup(&self.config.state_path);
        Ok(())
    }

    fn recover_previous_file(&mut self, previous: &Value) {
        if self.restore_file(previous).is_ok() {
            return;
        }
        if self.config.state_path.is_empty() || !self.store_readable {
            return;
        }
        // restore_file failed, so the live file may still hold the rejected write.
        // Keep the previous snapshot where startup will prefer it.
        let tmp = format!("{}.tmp", self.config.state_path);
        if recovery_tmp_write(&tmp, previous) {
            let _ = replace_state_file(&tmp, &self.config.state_path);
            if read_state_file(&self.config.state_path).as_ref() == Some(previous) {
                discard_recovery_backup(&self.config.state_path);
                return;
            }
            if read_state_file(&tmp).as_ref() == Some(previous) {
                return;
            }
        }
        let bak = format!("{}.bak", self.config.state_path);
        if std::fs::write(&bak, previous.to_string()).is_ok() {
            mark_backup_newer_than_live(&bak, &self.config.state_path);
            let _ = remove_rejected_live_file(&self.config.state_path);
        }
    }
}

#[cfg(test)]
thread_local! {
    static FAIL_FILE_RESTORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FAIL_RECOVERY_TMP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FAIL_LIVE_REMOVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn recovery_tmp_write(tmp: &str, previous: &Value) -> bool {
    #[cfg(test)]
    if FAIL_RECOVERY_TMP.with(|flag| flag.get()) {
        return false;
    }
    std::fs::write(tmp, previous.to_string()).is_ok()
}

fn remove_rejected_live_file(state_path: &str) -> bool {
    #[cfg(test)]
    if FAIL_LIVE_REMOVE.with(|flag| flag.get()) {
        return false;
    }
    std::fs::remove_file(state_path).is_ok()
}

fn read_state_file(path: &str) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn persist_temp_path(state_path: &str) -> String {
    let tmp = format!("{state_path}.tmp");
    if read_state_file(&tmp).is_some() {
        format!("{state_path}.next")
    } else {
        tmp
    }
}

fn file_mtime(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

fn snapshot_is_newer(candidate: &str, current: &str) -> bool {
    match (file_mtime(candidate), file_mtime(current)) {
        (Some(candidate_time), Some(current_time)) => candidate_time >= current_time,
        (Some(_), None) => true,
        _ => false,
    }
}

fn mark_backup_newer_than_live(bak: &str, state_path: &str) {
    let Some(live_time) = file_mtime(state_path) else {
        return;
    };
    if snapshot_is_strictly_newer(bak, state_path) {
        return;
    }
    let newer = live_time
        .checked_add(std::time::Duration::from_secs(1))
        .unwrap_or(live_time);
    let _ = std::fs::File::options()
        .write(true)
        .open(bak)
        .and_then(|file| file.set_modified(newer));
}

fn snapshot_is_strictly_newer(candidate: &str, current: &str) -> bool {
    match (file_mtime(candidate), file_mtime(current)) {
        (Some(candidate_time), Some(current_time)) => candidate_time > current_time,
        (Some(_), None) => true,
        _ => false,
    }
}

fn candidate_outranks(candidate: &str, current: &str, bak: &str) -> bool {
    if candidate == bak {
        snapshot_is_strictly_newer(candidate, current)
    } else {
        snapshot_is_newer(candidate, current)
    }
}

fn newest_readable_snapshot(state_path: &str) -> Option<String> {
    let tmp = format!("{state_path}.tmp");
    let next = format!("{state_path}.next");
    let bak = format!("{state_path}.bak");
    let mut chosen = None;
    if read_state_file(state_path).is_some() {
        chosen = Some(state_path.to_string());
    }
    for candidate in [&tmp, &next, &bak] {
        if read_state_file(candidate).is_none() {
            continue;
        }
        let take = match &chosen {
            Some(current) => candidate_outranks(candidate, current, &bak),
            None => true,
        };
        if take {
            chosen = Some(candidate.clone());
        }
    }
    chosen
}

fn promote_recovered_snapshot(state_path: &str) {
    let tmp = format!("{state_path}.tmp");
    let next = format!("{state_path}.next");
    let bak = format!("{state_path}.bak");
    if let Some(source) = newest_readable_snapshot(state_path) {
        if source != state_path {
            let _ = replace_state_file(&source, state_path);
        }
    }
    if read_state_file(state_path).is_some() {
        if read_state_file(&tmp).is_some() && !snapshot_is_newer(&tmp, state_path) {
            let _ = std::fs::remove_file(&tmp);
        }
        if read_state_file(&next).is_some() && !snapshot_is_newer(&next, state_path) {
            let _ = std::fs::remove_file(&next);
        }
        if read_state_file(&bak).is_some() && !snapshot_is_strictly_newer(&bak, state_path) {
            let _ = std::fs::remove_file(&bak);
        }
    }
}

fn discard_failed_temp(tmp: &str, _state_path: &str) {
    let _ = std::fs::remove_file(tmp);
}

fn discard_recovery_backup(state_path: &str) {
    let _ = std::fs::remove_file(format!("{state_path}.bak"));
}

fn replace_state_file(tmp: &str, dest: &str) -> Result<(), String> {
    if std::fs::rename(tmp, dest).is_ok() {
        return Ok(());
    }
    if !std::path::Path::new(dest).exists() {
        return Err("The host store is unavailable.".into());
    }
    let bak = format!("{dest}.bak");
    // Promoting .bak must not delete the source snapshot.
    let aside = if tmp == bak {
        format!("{dest}.rejected")
    } else {
        bak.clone()
    };
    let _ = std::fs::remove_file(&aside);
    if std::fs::rename(dest, &aside).is_err() {
        return Err("The host store is unavailable.".into());
    }
    if std::fs::rename(tmp, dest).is_err() {
        let _ = std::fs::rename(&aside, dest);
        return Err("The host store is unavailable.".into());
    }
    let _ = std::fs::remove_file(&aside);
    Ok(())
}

pub fn resolve_table_token(configured: &str, lan: bool) -> String {
    if configured.is_empty() || (lan && configured == "host-token") {
        random_secret()
    } else {
        configured.to_string()
    }
}

pub fn resolve_guest_token(configured: &str, lan: bool) -> String {
    if lan && (configured.is_empty() || configured == "host-token") {
        random_secret()
    } else {
        configured.to_string()
    }
}

pub fn resolve_signing_secret(configured: &str, lan: bool) -> Result<String, String> {
    if configured.is_empty() {
        if lan {
            return Err(
                "Set DM_PLATFORM_SIGNING_SECRET before binding the host on the LAN.".into(),
            );
        }
        return Ok(random_secret());
    }
    if lan && configured == "enedi-local-signing-secret" {
        return Err("Set DM_PLATFORM_SIGNING_SECRET before binding the host on the LAN.".into());
    }
    Ok(configured.to_string())
}

pub fn random_secret() -> String {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).expect("the host needs an OS random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn listen(host: &str, port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((host, port))
}

const MAX_CONNECTIONS: usize = 64;
const MAX_OBJECT_BODY: usize = 100 * 1024 * 1024;
const MAX_JSON_BODY: usize = 16 * 1024 * 1024;
const MAX_PORTRAIT_BODY: usize = 8 * 1024 * 1024;
const MAX_LOOP_BODY: usize = 24 * 1024 * 1024;
const MAX_TRANSCRIBE_BODY: usize = 25 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);
const BODY_DEADLINE: Duration = Duration::from_secs(60);
const MIN_BODY_BYTES_PER_SEC: u64 = 32 * 1024;
const MAX_PROXY_RESPONSE: usize = MAX_OBJECT_BODY + 1024 * 1024;

static OPEN_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

struct ConnGuard;

impl Drop for ConnGuard {
    fn drop(&mut self) {
        OPEN_CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn claim_connection() -> bool {
    loop {
        let open = OPEN_CONNECTIONS.load(Ordering::SeqCst);
        if open >= MAX_CONNECTIONS {
            return false;
        }
        if OPEN_CONNECTIONS
            .compare_exchange(open, open + 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return true;
        }
    }
}

pub fn serve(listener: TcpListener, host: Arc<Mutex<Host>>) -> std::io::Result<()> {
    for stream in listener.incoming() {
        let stream = stream?;
        if !claim_connection() {
            let mut busy = stream;
            let _ = busy.set_write_timeout(Some(WRITE_TIMEOUT));
            let _ = write_response(
                &mut busy,
                &json_response(503, json!({"error": "The host is busy."}), vec![]),
            );
            continue;
        }
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            let _guard = ConnGuard;
            let _ = handle_client(stream, host);
        });
    }
    Ok(())
}

pub fn handle_client(mut stream: TcpStream, host: Arc<Mutex<Host>>) -> std::io::Result<()> {
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let started = Instant::now();
    let mut request = match read_request_head(&mut stream, started + REQUEST_DEADLINE)? {
        RequestHead::Ready(request) => request,
        RequestHead::Refuse(response) => return write_response(&mut stream, &response),
    };
    if is_object_write(&request.method, &request.path) {
        let secret = {
            let host = host.lock().unwrap_or_else(|err| err.into_inner());
            host.config.signing_secret.clone()
        };
        let key = object_write_key(&request.path);
        let url = format!("https://packages.test/{key}?{}", request.query);
        if verify_object_url_for(secret.as_bytes(), &url, now_secs(), "PUT").is_err() {
            return write_response(
                &mut stream,
                &json_response(
                    403,
                    json!({"error": "The download link is unsigned."}),
                    vec![],
                ),
            );
        }
    }
    if let Some(refusal) = refuse_unauthorised_table_upload(&host, &request) {
        return write_response(&mut stream, &refusal);
    }
    let body_deadline = body_read_deadline(started, &request);
    if let Err(response) = read_request_body(&mut stream, &mut request, body_deadline) {
        return write_response(&mut stream, &response);
    }
    let upstream = {
        let host = host.lock().unwrap_or_else(|err| err.into_inner());
        host.config.table_upstream.clone()
    };
    if !upstream.is_empty() && is_table_route(&request.method, &request.path) {
        return proxy_table(&mut stream, &upstream, &request);
    }
    let response = dispatch_shared(&host, &request);
    write_response(&mut stream, &response)
}

fn is_table_route(method: &str, path: &str) -> bool {
    if path == "/" && method.eq_ignore_ascii_case("POST") {
        return false;
    }
    !(path.starts_with("/object/")
        || path == "/socialsync"
        || path == "/api/join"
        || is_shop_route(path))
}

fn proxy_table(
    stream: &mut TcpStream,
    upstream: &str,
    request: &HttpRequest,
) -> std::io::Result<()> {
    let target = parse_upstream(upstream)?;
    let mut remote = connect_upstream(&target)?;
    let query = if request.query.is_empty() {
        String::new()
    } else {
        format!("?{}", request.query)
    };
    let mut out = format!("{} {}{} HTTP/1.1\r\n", request.method, request.path, query);
    for (name, value) in &request.headers {
        if matches!(
            name.as_str(),
            "host"
                | "content-length"
                | "connection"
                | "keep-alive"
                | "proxy-connection"
                | "transfer-encoding"
                | "upgrade"
                | "te"
                | "trailer"
        ) {
            continue;
        }
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    let host_header = request
        .headers
        .get("host")
        .cloned()
        .unwrap_or_else(|| target.addr.clone());
    out.push_str(&format!("Host: {host_header}\r\n"));
    out.push_str("Connection: close\r\n");
    out.push_str(&format!("Content-Length: {}\r\n\r\n", request.body.len()));
    remote.write_all(out.as_bytes())?;
    remote.write_all(&request.body)?;
    let buf = read_upstream_response(&mut remote)?;
    stream.write_all(&buf)
}

fn read_upstream_response(remote: &mut UpstreamStream) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 1_000_000 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "The table upstream sent headers that are too large.",
            ));
        }
        let n = remote.read(&mut tmp)?;
        if n == 0 {
            return Ok(buf);
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > MAX_PROXY_RESPONSE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "The table upstream sent a response that is too large.",
            ));
        }
    }
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(buf.len());
    let headers = String::from_utf8_lossy(&buf[..header_end]).to_ascii_lowercase();
    if headers
        .lines()
        .any(|line| line.starts_with("transfer-encoding:") && line.contains("chunked"))
    {
        read_chunked_body(remote, &mut buf)?;
        return Ok(buf);
    }
    if let Some(length) = headers.lines().find_map(|line| {
        line.strip_prefix("content-length:")
            .and_then(|value| value.trim().parse::<usize>().ok())
    }) {
        let want = header_end.saturating_add(length);
        while buf.len() < want {
            let n = remote.read(&mut tmp)?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if buf.len() > MAX_PROXY_RESPONSE {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "The table upstream sent a response that is too large.",
                ));
            }
        }
        buf.truncate(want.min(buf.len()));
        return Ok(buf);
    }
    loop {
        let n = remote.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > MAX_PROXY_RESPONSE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "The table upstream sent a response that is too large.",
            ));
        }
    }
    Ok(buf)
}

fn fill_upstream(
    remote: &mut UpstreamStream,
    buf: &mut Vec<u8>,
    want: usize,
) -> std::io::Result<()> {
    let mut tmp = [0u8; 8192];
    while buf.len() < want {
        let n = remote.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > MAX_PROXY_RESPONSE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "The table upstream sent a response that is too large.",
            ));
        }
    }
    Ok(())
}

fn read_chunked_body(remote: &mut UpstreamStream, buf: &mut Vec<u8>) -> std::io::Result<()> {
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(buf.len());
    let mut pos = header_end;
    loop {
        loop {
            if buf[pos..].windows(2).any(|w| w == b"\r\n") {
                break;
            }
            let before = buf.len();
            fill_upstream(remote, buf, before + 1)?;
            if buf.len() == before {
                return Ok(());
            }
        }
        let line_end = pos
            + buf[pos..]
                .windows(2)
                .position(|w| w == b"\r\n")
                .unwrap_or(0);
        let size_text = std::str::from_utf8(&buf[pos..line_end]).unwrap_or("");
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "The table upstream sent a bad chunk size.",
                )
            })?;
        pos = line_end + 2;
        if size == 0 {
            fill_upstream(remote, buf, pos + 2)?;
            if buf.len() >= pos + 2 {
                buf.truncate(pos + 2);
            }
            return Ok(());
        }
        fill_upstream(remote, buf, pos + size + 2)?;
        if buf.len() < pos + size + 2 {
            return Ok(());
        }
        pos += size + 2;
    }
}

struct UpstreamTarget {
    tls: bool,
    addr: String,
    hostname: String,
}

enum UpstreamStream {
    Plain(TcpStream),
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl Read for UpstreamStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for UpstreamStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

fn parse_upstream(upstream: &str) -> std::io::Result<UpstreamTarget> {
    let trimmed = upstream.trim().trim_end_matches('/');
    let (tls, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        (false, rest)
    } else {
        (false, trimmed)
    };
    let hostport = rest.split('/').next().unwrap_or(rest);
    if hostport.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "The table upstream is empty.",
        ));
    }
    let hostname = hostport
        .rsplit_once(':')
        .map(|(host, _)| host)
        .unwrap_or(hostport)
        .trim_matches(|ch| ch == '[' || ch == ']')
        .to_string();
    let addr = if hostport.contains(':') {
        hostport.to_string()
    } else if tls {
        format!("{hostport}:443")
    } else {
        format!("{hostport}:80")
    };
    Ok(UpstreamTarget {
        tls,
        addr,
        hostname,
    })
}

fn connect_upstream(target: &UpstreamTarget) -> std::io::Result<UpstreamStream> {
    let tcp = TcpStream::connect(&target.addr)?;
    tcp.set_read_timeout(Some(READ_TIMEOUT))?;
    tcp.set_write_timeout(Some(WRITE_TIMEOUT))?;
    if !target.tls {
        return Ok(UpstreamStream::Plain(tcp));
    }
    let connector = native_tls::TlsConnector::new().map_err(tls_error)?;
    let tls = connector
        .connect(&target.hostname, tcp)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err.to_string()))?;
    Ok(UpstreamStream::Tls(Box::new(tls)))
}

fn tls_error(err: native_tls::Error) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, err.to_string())
}

fn dispatch_shared(host: &Arc<Mutex<Host>>, request: &HttpRequest) -> HttpResponse {
    if request.path == "/socialsync" || (request.path == "/" && request.method == "POST") {
        return social_unlocked(host, request);
    }
    if is_shop_route(&request.path) {
        return shop_unlocked(host, request);
    }
    if request.path.starts_with("/object/") && (request.method == "PUT" || request.method == "POST")
    {
        return object_unlocked(host, request);
    }
    if request.path.starts_with("/object/") {
        let (secret, method) = {
            let host = host.lock().unwrap_or_else(|err| err.into_inner());
            let method = if request.method == "PUT" || request.method == "POST" {
                "PUT"
            } else {
                "GET"
            };
            (host.config.signing_secret.clone(), method)
        };
        let key = request.path.trim_start_matches("/object/");
        let url = format!("https://packages.test/{key}?{}", request.query);
        if verify_object_url_for(secret.as_bytes(), &url, now_secs(), method).is_err() {
            return json_response(
                403,
                json!({"error": "The download link is unsigned."}),
                vec![],
            );
        }
        retry_database_load_shared(host);
    }
    let mut host = host.lock().unwrap_or_else(|err| err.into_inner());
    dispatch(&mut host, request)
}

fn retry_database_load_shared(host: &Arc<Mutex<Host>>) {
    let url = {
        let host = host.lock().unwrap_or_else(|err| err.into_inner());
        if host.config.database_url.is_empty() || host.db_loaded {
            return;
        }
        host.config.database_url.clone()
    };
    let Ok(mut client) = crate::platform::neon::connect(&url) else {
        return;
    };
    let Ok(state) = crate::platform::neon::load_state(&mut client) else {
        return;
    };
    let mut host = host.lock().unwrap_or_else(|err| err.into_inner());
    if host.db_loaded {
        return;
    }
    host.platform_state = crate::platform::neon::merge_loaded_state(&host.platform_state, &state);
    host.db_loaded = true;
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

enum RequestHead {
    Ready(HttpRequest),
    Refuse(HttpResponse),
}

fn is_object_write(method: &str, path: &str) -> bool {
    (path.starts_with("/object/") || path.starts_with("/api/object/"))
        && (method == "PUT" || method == "POST")
}

fn object_write_key(path: &str) -> &str {
    path.trim_start_matches("/api/object/")
        .trim_start_matches("/object/")
}

fn table_upload_limit(path: &str, method: &str) -> Option<usize> {
    if method != "POST" {
        return None;
    }
    match path {
        "/api/portraits" => Some(MAX_PORTRAIT_BODY),
        "/api/audio" => Some(MAX_LOOP_BODY),
        "/api/transcribe" => Some(MAX_TRANSCRIBE_BODY),
        _ => None,
    }
}

fn body_limit(path: &str, method: &str) -> usize {
    if is_object_write(method, path) {
        MAX_OBJECT_BODY
    } else if let Some(limit) = table_upload_limit(path, method) {
        limit
    } else {
        MAX_JSON_BODY
    }
}

fn refuse_unauthorised_table_upload(
    host: &Arc<Mutex<Host>>,
    request: &HttpRequest,
) -> Option<HttpResponse> {
    table_upload_limit(&request.path, &request.method)?;
    let host = host.lock().unwrap_or_else(|err| err.into_inner());
    let role = token_role(
        supplied_token(request),
        &host.config.token,
        &host.config.guest_token,
    );
    let allowed = match request.path.as_str() {
        "/api/transcribe" => role.is_some(),
        "/api/portraits" | "/api/audio" => {
            if host.config.guest_token.is_empty() {
                role.is_some()
            } else {
                role == Some("host")
            }
        }
        _ => true,
    };
    if allowed {
        None
    } else {
        Some(json_response(403, json!({"error": "unauthorized"}), vec![]))
    }
}

fn body_read_deadline(started: Instant, request: &HttpRequest) -> Instant {
    let scaled_upload = is_object_write(&request.method, &request.path)
        || table_upload_limit(&request.path, &request.method).is_some();
    if !scaled_upload {
        return started + BODY_DEADLINE;
    }
    let length = request
        .headers
        .get("content-length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let scaled = length.div_ceil(MIN_BODY_BYTES_PER_SEC);
    started + Duration::from_secs(scaled.max(BODY_DEADLINE.as_secs()))
}

fn set_read_deadline(stream: &TcpStream, deadline: Instant) -> std::io::Result<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "The request took too long.",
        ));
    }
    stream.set_read_timeout(Some(remaining.min(READ_TIMEOUT)))
}

fn deadline_passed(deadline: Instant) -> bool {
    Instant::now() >= deadline
}

fn read_request_head(stream: &mut TcpStream, deadline: Instant) -> std::io::Result<RequestHead> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        set_read_deadline(stream, deadline)?;
        let n = stream.read(&mut tmp)?;
        if deadline_passed(deadline) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "The request took too long.",
            ));
        }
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
        .unwrap_or(0);
    if length > body_limit(&path, &method) {
        return Ok(RequestHead::Refuse(json_response(
            413,
            json!({"error": "That request is too large."}),
            vec![],
        )));
    }
    Ok(RequestHead::Ready(HttpRequest {
        method,
        path,
        query,
        headers,
        body: buf[header_end..].to_vec(),
    }))
}

fn read_request_body(
    stream: &mut TcpStream,
    request: &mut HttpRequest,
    deadline: Instant,
) -> Result<(), HttpResponse> {
    let length = request
        .headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut tmp = [0u8; 1024];
    while request.body.len() < length {
        if set_read_deadline(stream, deadline).is_err() {
            return Err(json_response(
                400,
                json!({"error": "The request body was incomplete."}),
                vec![],
            ));
        }
        let n = stream.read(&mut tmp).map_err(|_| {
            json_response(
                400,
                json!({"error": "The request body was incomplete."}),
                vec![],
            )
        })?;
        if deadline_passed(deadline) {
            return Err(json_response(
                400,
                json!({"error": "The request body was incomplete."}),
                vec![],
            ));
        }
        if n == 0 {
            break;
        }
        request.body.extend_from_slice(&tmp[..n]);
    }
    if request.body.len() < length {
        return Err(json_response(
            400,
            json!({"error": "The request body was incomplete."}),
            vec![],
        ));
    }
    request.body.truncate(length);
    Ok(())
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
        if !authorised(host, request) {
            return json_response(403, json!({"error": "unauthorized"}), vec![]);
        }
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
        return object(host, request, &object_bytes(host));
    }
    if request.path == "/socialsync" || request.path == "/" && request.method == "POST" {
        return social(host, request);
    }
    if is_shop_route(&request.path) {
        return shop(host, request, &object_bytes(host), None);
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
    let mut providers = json!({
        "signing_secret": host.config.signing_secret,
        "issuer": host.config.issuer,
        "live": host.config.live,
        "schedule_secret": host.config.schedule_secret,
    });
    if !host.config.jwks_url.is_empty() {
        providers["jwks_url"] = json!(host.config.jwks_url);
    }
    let mut secrets = serde_json::Map::new();
    for key in [
        "X_BEARER_TOKEN",
        "DISCORD_BOT_TOKEN",
        "INSTAGRAM_TOKEN",
        "TIKTOK_CLIENT_KEY",
        "TIKTOK_CLIENT_SECRET",
        "TIKTOK_REFRESH_TOKEN",
    ] {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                secrets.insert(key.into(), json!(value));
            }
        }
    }
    if !secrets.is_empty() {
        providers["secrets"] = Value::Object(secrets);
    }
    if let (Ok(bucket), Ok(access), Ok(secret)) = (
        std::env::var("SHOP_BUCKET").or_else(|_| std::env::var("AWS_S3_BUCKET")),
        std::env::var("AWS_ACCESS_KEY_ID"),
        std::env::var("AWS_SECRET_ACCESS_KEY"),
    ) {
        providers["s3"] = json!({
            "bucket": bucket,
            "access_key": access,
            "secret_key": secret,
            "endpoint": std::env::var("AWS_ENDPOINT_URL_S3")
                .or_else(|_| std::env::var("AWS_ENDPOINT_URL"))
                .unwrap_or_else(|_| "https://s3.amazonaws.com".into()),
            "region": std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".into()),
        });
    }
    providers
}

fn object_origin(host: &Host) -> String {
    if !host.config.public_url.is_empty() {
        return host.config.public_url.trim_end_matches('/').to_string();
    }
    if host.config.lan {
        if let Some(ip) = crate::table_host::lan_ips().into_iter().next() {
            return format!("http://{ip}:{}", host.config.port);
        }
    }
    format!("http://127.0.0.1:{}", host.config.port)
}

/// Read what other hosts have saved since this one last did.
fn refresh(host: &mut Host) -> Option<postgres::Client> {
    if host.config.database_url.is_empty() {
        return None;
    }
    let mut client = crate::platform::neon::connect(&host.config.database_url).ok()?;
    let state = crate::platform::neon::load_state(&mut client).ok()?;
    host.platform_state = crate::platform::neon::merge_loaded_state(&host.platform_state, &state);
    host.read_state = Some(host.platform_state.clone());
    Some(client)
}

fn attach_account(host: &mut Host, request: &HttpRequest) {
    if host.config.database_url.is_empty() {
        return;
    }
    let Some(auth) = request.headers.get("authorization") else {
        return;
    };
    let Some(token) = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
    else {
        return;
    };
    let providers = providers(host);
    let jwks = match providers.get("jwks_url").and_then(Value::as_str) {
        Some(url) if !url.is_empty() => {
            Some(crate::platform::fetch::fetch_jwks(url).unwrap_or_else(|_| json!({"keys": []})))
        }
        _ => None,
    };
    let Ok(claims) = crate::platform::verify_session(
        token,
        now_secs(),
        &host.config.issuer,
        host.config.signing_secret.as_bytes(),
        jwks.as_ref(),
    ) else {
        return;
    };
    let Some(mut client) = refresh(host) else {
        return;
    };
    if let Ok(Some(profile)) = crate::platform::neon::seller_profile(&mut client, &claims.sub) {
        if !host.platform_state.is_object() {
            host.platform_state = json!({});
        }
        if !host.platform_state["accounts"].is_object() {
            host.platform_state["accounts"] = json!({});
        }
        host.platform_state["accounts"][&claims.sub] = profile;
        if crate::platform::neon::is_admin(&mut client, &claims.sub).unwrap_or(false) {
            host.platform_state["accounts"][&claims.sub]["admin"] = json!(true);
        }
    }
}

fn shop(host: &mut Host, request: &HttpRequest, blobs: &Bytes, ai: Option<Value>) -> HttpResponse {
    attach_account(host, request);
    let reply = shop_service(host, request, "shop", blobs, ai);
    platform_reply(host, reply, true)
}

fn shop_service(
    host: &Host,
    request: &HttpRequest,
    op: &str,
    blobs: &Bytes,
    ai: Option<Value>,
) -> Result<String, String> {
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(json!({}));
    let mut headers = serde_json::Map::new();
    if let Some(auth) = request.headers.get("authorization") {
        headers.insert("authorization".into(), json!(auth));
    }
    let mut providers = providers(host);
    if let Some(ai) = ai {
        providers["ai"] = ai;
    }
    platform::platform_service_with(
        &json!({
            "op": op,
            "route": shop_route(&request.path),
            "method": request.method,
            "now": now_secs(),
            "headers": headers,
            "body": body,
            "state": host.platform_state,
            "providers": providers,
        })
        .to_string(),
        blobs.clone(),
    )
}

/// Ask the AI reviewer about a package that is about to be checked. This runs
/// before the store is held, so other people's requests do not wait for it.
fn ai_review(host: &Arc<Mutex<Host>>, request: &HttpRequest) -> Option<Value> {
    if !matches!(
        shop_route(&request.path),
        "/submit/finish" | "/admin/recheck"
    ) {
        return None;
    }
    let setting = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let (base, key) = match setting("SHOP_AI_KEY") {
        Some(key) => (
            setting("SHOP_AI_BASE_URL").unwrap_or_else(|| "https://api.openai.com".into()),
            key,
        ),
        None => (
            setting("NEON_AI_GATEWAY_BASE_URL")?,
            setting("NEON_AI_GATEWAY_TOKEN")?,
        ),
    };
    let model = setting("SHOP_AI_MODEL").unwrap_or_else(|| "gpt-5-mini".into());
    let mut local = host
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .detached();
    attach_account(&mut local, request);
    let blobs = object_bytes(&local);
    let reply = shop_service(&local, request, "ai_prompt", &blobs, None).ok()?;
    let reply: Value = serde_json::from_str(&reply).ok()?;
    (reply["ok"] == json!(true))
        .then(|| platform::fetch::ask_reviewer(&base, &key, &model, &reply["result"]))
}

fn social(host: &mut Host, request: &HttpRequest) -> HttpResponse {
    attach_account(host, request);
    if request.method != "POST" {
        return json_response(405, json!({"error": "POST only"}), vec![]);
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(json!({}));
    let mut headers = serde_json::Map::new();
    if let Some(auth) = request.headers.get("authorization") {
        headers.insert("authorization".into(), json!(auth));
    }
    if schedule_header_ok(host, request) {
        refresh(host);
        if let Some(trigger) = request.headers.get("x-neon-trigger-invocation-id") {
            headers.insert("x-neon-trigger-invocation-id".into(), json!(trigger));
        }
        if let Some(secret) = request.headers.get("x-enedi-schedule-secret") {
            headers.insert("x-enedi-schedule-secret".into(), json!(secret));
        }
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

fn schedule_header_ok(host: &Host, request: &HttpRequest) -> bool {
    if host.config.schedule_secret.is_empty() {
        return false;
    }
    request
        .headers
        .get("x-enedi-schedule-secret")
        .map(String::as_str)
        == Some(host.config.schedule_secret.as_str())
}

fn shop_unlocked(host: &Arc<Mutex<Host>>, request: &HttpRequest) -> HttpResponse {
    let ai = ai_review(host, request);
    mutate_unlocked(host, |local, blobs| shop(local, request, blobs, ai))
}

fn social_unlocked(host: &Arc<Mutex<Host>>, request: &HttpRequest) -> HttpResponse {
    mutate_unlocked(host, |local, _| social(local, request))
}

fn object_unlocked(host: &Arc<Mutex<Host>>, request: &HttpRequest) -> HttpResponse {
    mutate_unlocked(host, |local, blobs| object(local, request, blobs))
}

/// Bytes beside the state file or in the bucket. A host without a state file
/// keeps them in the state itself.
type Bytes = Option<Rc<Blobs>>;

fn object_bytes(host: &Host) -> Bytes {
    let path = &host.config.state_path;
    (!path.is_empty()).then(|| {
        Rc::new(Blobs::beside(
            path,
            ObjectStore::from_providers(&providers(host)),
        ))
    })
}

fn mutate_unlocked(
    host: &Arc<Mutex<Host>>,
    run: impl FnOnce(&mut Host, &Bytes) -> HttpResponse,
) -> HttpResponse {
    let writes = {
        let host = host.lock().unwrap_or_else(|err| err.into_inner());
        Arc::clone(&host.writes)
    };
    let _guard: MutexGuard<'_, ()> = writes.lock().unwrap_or_else(|err| err.into_inner());
    let mut local = {
        let mut host = host.lock().unwrap_or_else(|err| err.into_inner());
        host.retry_database_load();
        if !host.can_write() {
            return json_response(
                503,
                json!({"error": "The host store is unavailable."}),
                vec![],
            );
        }
        host.detached()
    };
    let blobs = object_bytes(&local);
    let mut response = run(&mut local, &blobs);
    if response.status < 400 {
        let mut host = host.lock().unwrap_or_else(|err| err.into_inner());
        let previous = host.platform_state.clone();
        host.platform_state = local.platform_state;
        host.read_state = local.read_state;
        if let Err(message) = host.persist(&previous) {
            host.platform_state = previous;
            let (status, message) = if message == CHANGED_ELSEWHERE {
                (409, message)
            } else {
                (503, "The host store is unavailable.".into())
            };
            return json_response(status, json!({ "error": message }), vec![]);
        }
        let (config, state) = (host.config.clone(), providers(&host));
        let held = blobs.is_none().then(|| host.platform_state.clone());
        drop(host);
        if let Some(blobs) = &blobs {
            if blobs.flush().is_err() {
                return json_response(
                    503,
                    json!({"error": "The upload could not be stored. Try again."}),
                    vec![],
                );
            }
        }
        if let Some(store) = ObjectStore::from_providers(&state) {
            let uploaded = held.is_none_or(|held| upload_local_objects(&held, &store).is_ok());
            if uploaded {
                let in_bucket = |key: &str| blobs.as_ref().is_none_or(|blobs| blobs.in_bucket(key));
                rewrite_response_s3_gets(
                    &mut response,
                    &store,
                    config.signing_secret.as_bytes(),
                    now_secs(),
                    &in_bucket,
                );
            }
        }
    }
    response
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
    let status = value.get("status").and_then(Value::as_u64).unwrap_or(500) as u16;
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        if let Some(state) = value.get("state") {
            let previous = host.platform_state.clone();
            host.platform_state = state.clone();
            if host.persist(&previous).is_err() {
                host.platform_state = previous;
                return json_response(
                    503,
                    json!({"error": "The host store is unavailable."}),
                    vec![],
                );
            }
        }
        let mut result = value.get("result").cloned().unwrap_or(json!({}));
        rewrite_object_urls(&mut result, &object_origin(host));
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

fn rewrite_object_urls(value: &mut Value, origin: &str) {
    match value {
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("https://packages.test/") {
                *text = format!("{origin}/object/{rest}");
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_object_urls(item, origin);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                rewrite_object_urls(child, origin);
            }
        }
        _ => {}
    }
}

fn upload_local_objects(state: &Value, store: &ObjectStore) -> Result<(), String> {
    let Some(objects) = state.get("objects").and_then(Value::as_object) else {
        return Ok(());
    };
    for (key, value) in objects {
        let Some(encoded) = value.as_str() else {
            continue;
        };
        let Some(bytes) = b64_decode(encoded) else {
            continue;
        };
        store.put(key, &bytes, content_type(key))?;
    }
    Ok(())
}

pub fn s3_expires_seconds(expires: i64, now: i64) -> i64 {
    if expires > 1_000_000_000 {
        (expires - now).max(1)
    } else {
        expires.max(1)
    }
}

fn rewrite_response_s3_gets(
    response: &mut HttpResponse,
    store: &ObjectStore,
    secret: &[u8],
    now: i64,
    in_bucket: &dyn Fn(&str) -> bool,
) {
    let Ok(mut value) = serde_json::from_slice::<Value>(&response.body) else {
        return;
    };
    rewrite_s3_urls(&mut value, store, secret, now, in_bucket);
    response.body = value.to_string().into_bytes();
}

fn signed_object_grant(secret: &[u8], url: &str, now: i64) -> Option<(String, String, i64)> {
    if !(url.starts_with("https://packages.test/") || url.contains("/object/")) {
        return None;
    }
    let query = url.split_once('?')?.1;
    let mut method = String::new();
    let mut expires = 0i64;
    for pair in query.split('&') {
        if let Some((name, value)) = pair.split_once('=') {
            match name {
                "method" => method = value.to_ascii_uppercase(),
                "expires" => expires = value.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    if method != "GET" && method != "PUT" {
        return None;
    }
    let key = verify_object_url_for(secret, url, now, &method).ok()?;
    Some((method, key, expires))
}

fn rewrite_s3_urls(
    value: &mut Value,
    store: &ObjectStore,
    secret: &[u8],
    now: i64,
    in_bucket: &dyn Fn(&str) -> bool,
) {
    match value {
        Value::String(text) => {
            if let Some((method, key, expires)) = signed_object_grant(secret, text, now) {
                if method == "GET" && in_bucket(&key) {
                    *text = store.presign(&method, &key, s3_expires_seconds(expires, now));
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_s3_urls(item, store, secret, now, in_bucket);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                rewrite_s3_urls(child, store, secret, now, in_bucket);
            }
        }
        _ => {}
    }
}

fn object(host: &mut Host, request: &HttpRequest, blobs: &Bytes) -> HttpResponse {
    let key = request.path.trim_start_matches("/object/");
    let url = format!("https://packages.test/{key}?{}", request.query);
    let method = if request.method == "PUT" || request.method == "POST" {
        "PUT"
    } else {
        "GET"
    };
    if verify_object_url_for(
        host.config.signing_secret.as_bytes(),
        &url,
        now_secs(),
        method,
    )
    .is_err()
    {
        return json_response(
            403,
            json!({"error": "The download link is unsigned."}),
            vec![],
        );
    }
    if request.method == "PUT" || request.method == "POST" {
        let mut body = json!({ "key": key });
        if blobs.is_none() {
            body["bytes_b64"] = json!(b64_encode(&request.body));
        }
        let reply = platform::platform_service_with(
            &json!({
                "op": "shop",
                "route": "/upload",
                "method": "PUT",
                "now": now_secs(),
                "state": host.platform_state,
                "providers": providers(host),
                "body": body,
            })
            .to_string(),
            blobs.clone(),
        );
        let response = platform_reply(host, reply, true);
        if let (Some(blobs), true) = (blobs, response.status < 400) {
            blobs.put(key, request.body.clone());
        }
        return response;
    }
    if request.method != "GET" {
        return text(405, "GET or PUT only.");
    }
    let stored = host
        .platform_state
        .get("objects")
        .and_then(|objects| objects.get(key))
        .and_then(Value::as_str)
        .and_then(b64_decode)
        .or_else(|| match blobs {
            Some(blobs) => blobs.get(key),
            None => ObjectStore::from_providers(&providers(host))?.get(key).ok(),
        });
    match stored {
        Some(bytes) => HttpResponse {
            status: 200,
            headers: vec![("Content-Type".into(), content_type(key).into())],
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
    use std::time::{Duration, Instant};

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

    fn peer_released(stream: &mut TcpStream) -> bool {
        // macOS returns EINVAL from set_read_timeout after the peer has
        // fully closed, even when a reply is still buffered.
        if let Err(err) = stream.set_read_timeout(Some(Duration::from_secs(2))) {
            if err.kind() != std::io::ErrorKind::InvalidInput {
                panic!("read timeout: {err}");
            }
            let _ = stream.set_nonblocking(true);
        }
        let mut buf = [0u8; 64];
        match stream.read(&mut buf) {
            Ok(_) => true,
            Err(err)
                if err.kind() == std::io::ErrorKind::TimedOut
                    || err.kind() == std::io::ErrorKind::WouldBlock =>
            {
                false
            }
            Err(_) => true,
        }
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

    #[test]
    fn unauthenticated_join_does_not_disclose_tokens() {
        let (port, host) = start(HostConfig {
            token: "host-token".into(),
            guest_token: "guest-invite".into(),
            ..HostConfig::default()
        });
        let before = host.lock().unwrap().platform_state.clone();
        let denied = call(port, "GET /api/join HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(denied.contains("403"), "{denied}");
        assert!(!denied.contains("guest-invite"), "{denied}");
        assert!(!denied.contains("host-token"), "{denied}");
        assert_eq!(host.lock().unwrap().platform_state, before);
        let allowed = call(
            port,
            "GET /api/join HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: dm_token=host-token\r\n\r\n",
        );
        assert!(allowed.contains("guest-invite"), "{allowed}");
    }

    #[test]
    fn a_download_signature_cannot_replace_an_object() {
        let (port, host) = start(HostConfig::default());
        let now = now_secs();
        let key = "submissions/seller-1/x/package.zip";
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "objects": { key: b64_encode(b"original-bytes") }
            });
        }
        let download =
            crate::platform::sign_object_url(b"enedi-local-signing-secret", key, now + 600);
        let query = download.split_once('?').unwrap().1;
        let put = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        assert!(put.contains("403"), "{put}");
        let stored = host.lock().unwrap().platform_state["objects"][key]
            .as_str()
            .and_then(b64_decode)
            .unwrap();
        assert_eq!(stored, b"original-bytes");
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let written = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        assert!(
            written.contains("200") || written.contains("stored"),
            "{written}"
        );
    }

    #[test]
    fn lan_object_links_use_a_reachable_host() {
        let (port, host) = start(HostConfig {
            lan: true,
            public_url: "https://table.example".into(),
            ..HostConfig::default()
        });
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
        assert!(
            started.contains("https://table.example/object/"),
            "{started}"
        );
        assert!(!started.contains("http://127.0.0.1:"), "{started}");
    }

    #[test]
    fn lan_defaults_are_not_the_compiled_secrets() {
        let token = resolve_table_token("", true);
        assert_ne!(token, "host-token");
        assert_ne!(token, "");
        assert_eq!(
            resolve_table_token("printed-invite", true),
            "printed-invite"
        );
        assert!(resolve_signing_secret("enedi-local-signing-secret", true).is_err());
        assert!(resolve_signing_secret("", true).is_err());
        let local = resolve_signing_secret("", false).unwrap();
        assert_ne!(local, "enedi-local-signing-secret");
        let guest = resolve_guest_token("", true);
        assert_ne!(guest, "");
        assert_ne!(guest, "host-token");
        assert_eq!(resolve_guest_token("printed-guest", true), "printed-guest");
    }

    #[test]
    fn a_client_trigger_header_does_not_run_social_sync() {
        let (port, host) = start(HostConfig {
            schedule_secret: "schedule-secret".into(),
            ..HostConfig::default()
        });
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "accounts": {
                    "admin-1": {
                        "name": "Admin",
                        "email_verified": true,
                        "banned": false,
                        "admin": true
                    }
                },
                "social_accounts": {
                    "bluesky": {"platform": "bluesky", "handle": "enedi.bsky.social", "enabled": true}
                },
                "posts": {}
            });
        }
        let before = host.lock().unwrap().platform_state.clone();
        let forged = call(
            port,
            "POST /socialsync HTTP/1.1\r\nHost: 127.0.0.1\r\nx-neon-trigger-invocation-id: tick-forged\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(forged.contains("401"), "{forged}");
        assert_eq!(host.lock().unwrap().platform_state, before);
        let attested = call(
            port,
            "POST /socialsync HTTP/1.1\r\nHost: 127.0.0.1\r\nx-neon-trigger-invocation-id: tick-ok\r\nx-enedi-schedule-secret: schedule-secret\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(
            attested.contains("200") || attested.contains("report"),
            "{attested}"
        );
    }

    #[test]
    fn s3_presign_uses_remaining_seconds_not_the_absolute_expiry() {
        assert_eq!(s3_expires_seconds(1_767_000_600, 1_767_000_000), 600);
        assert_eq!(s3_expires_seconds(900, 1_767_000_000), 900);
    }

    #[test]
    fn s3_rewrite_signs_only_authorized_package_urls() {
        let secret = b"enedi-local-signing-secret";
        let now = 1_767_000_000;
        let store = crate::platform::objects::ObjectStore {
            endpoint: "https://s3.example".into(),
            bucket: "shop".into(),
            region: "us-east-1".into(),
            access_key: "AKIAEXAMPLE".into(),
            secret_key: "s3-secret".into(),
        };
        let victim = "submissions/seller-2/victim/package.zip";
        let forged_put = format!("https://packages.test/{victim}?method=PUT");
        let forged_delete = format!("https://packages.test/{victim}?method=DELETE");
        let signed_get = crate::platform::sign_object_url(secret, victim, now + 900);
        let tampered_put = signed_get.replace("method=GET", "method=PUT");
        let signed_put = crate::platform::sign_object_url_for(
            secret,
            "submissions/seller-1/own/package.zip",
            now + 1800,
            "PUT",
        );
        let mut result = json!({
            "title": forged_put,
            "item_id": forged_delete,
            "url": signed_get,
            "tampered": tampered_put,
            "upload_url": signed_put,
        });
        rewrite_s3_urls(&mut result, &store, secret, now, &|_| true);
        assert_eq!(result["title"], forged_put, "{result}");
        assert_eq!(result["item_id"], forged_delete, "{result}");
        assert_eq!(result["tampered"], tampered_put, "{result}");
        let download = result["url"].as_str().unwrap();
        assert!(
            download.starts_with("https://s3.example/shop/"),
            "{download}"
        );
        assert!(download.contains(victim), "{download}");
        assert!(download.contains("X-Amz-Signature="), "{download}");
        assert!(!download.contains("method=PUT"), "{download}");
        assert_eq!(result["upload_url"], signed_put, "{result}");
    }

    fn start_body(item_id: &str, title: &str) -> String {
        json!({
            "kind": "scenario",
            "item_id": item_id,
            "title": title,
            "package": {"bytes": 12, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
            "declarations": {"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true}
        })
        .to_string()
    }

    fn seller_token(sub: &str) -> String {
        sign_token(
            b"enedi-local-signing-secret",
            sub,
            "https://auth.test",
            now_secs() + 600,
        )
    }

    fn start_upstream() -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = listen("127.0.0.1", 0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                recorded
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nUPSTREAM",
                );
            }
        });
        thread::sleep(Duration::from_millis(20));
        (port, seen)
    }

    fn start_body_upstream() -> u16 {
        let listener = listen("127.0.0.1", 0).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(header_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..header_end + 4]);
                        let length = head
                            .lines()
                            .find_map(|line| {
                                line.split_once(':').and_then(|(name, value)| {
                                    name.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                            })
                            .unwrap_or(0);
                        if buf.len() >= header_end + 4 + length {
                            break;
                        }
                    }
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nUPSTREAM",
                );
            }
        });
        thread::sleep(Duration::from_millis(20));
        port
    }

    fn send_progressing_body(stream: &mut TcpStream, body: &[u8]) {
        let started = Instant::now();
        let mut sent = 0;
        while sent < body.len() {
            let end = (sent + 48 * 1024).min(body.len());
            stream.write_all(&body[sent..end]).unwrap_or_else(|err| {
                panic!("a progressing upload must stay open past one minute: {err}");
            });
            sent = end;
            if sent < body.len() {
                thread::sleep(Duration::from_millis(1100));
            }
        }
        assert!(
            started.elapsed() > Duration::from_secs(60),
            "the upload must keep sending past the one-minute body deadline"
        );
    }

    #[test]
    fn concurrent_shop_starts_keep_both_submissions() {
        let dir = std::env::temp_dir().join(format!("enedi-host-{}", random_secret()));
        std::fs::create_dir_all(&dir).unwrap();
        let state_path = dir.join("platform-host.json");
        let (port, host) = start(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "accounts": {
                    "seller-1": {
                        "name": "Ada",
                        "email_verified": true,
                        "banned": false,
                        "admin": false
                    },
                    "seller-2": {
                        "name": "Bea",
                        "email_verified": true,
                        "banned": false,
                        "admin": false
                    }
                }
            });
        }
        let first = start_body("fog-chapel", "Fog chapel");
        let second = start_body("ash-keep", "Ash keep");
        let token_a = seller_token("seller-1");
        let token_b = seller_token("seller-2");
        let req_a = format!(
            "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token_a}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{first}",
            first.len()
        );
        let req_b = format!(
            "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token_b}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{second}",
            second.len()
        );
        let mut lost = false;
        for _ in 0..12 {
            {
                let mut host = host.lock().unwrap();
                host.platform_state["submissions"] = json!({});
            }
            let port_a = port;
            let port_b = port;
            let left = req_a.clone();
            let right = req_b.clone();
            let a = thread::spawn(move || call(port_a, &left));
            let b = thread::spawn(move || call(port_b, &right));
            let started_a = a.join().unwrap();
            let started_b = b.join().unwrap();
            assert!(started_a.contains("upload_url"), "{started_a}");
            assert!(started_b.contains("upload_url"), "{started_b}");
            let state = host.lock().unwrap().platform_state.clone();
            let submissions = state
                .get("submissions")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if submissions.len() < 2 {
                lost = true;
                break;
            }
            let saved = std::fs::read_to_string(&state_path).unwrap_or_default();
            assert!(
                serde_json::from_str::<Value>(&saved).is_ok(),
                "concurrent persist left unreadable JSON: {saved}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!lost, "a later shop commit dropped the earlier submission");
    }

    #[test]
    fn proxied_table_requests_keep_the_client_host() {
        let (upstream, seen) = start_upstream();
        let (port, _) = start(HostConfig {
            table_upstream: format!("127.0.0.1:{upstream}"),
            ..HostConfig::default()
        });
        let reply = call(
            port,
            "GET /library HTTP/1.1\r\nHost: table.example:9000\r\n\r\n",
        );
        assert!(reply.contains("UPSTREAM"), "{reply}");
        let recorded = seen.lock().unwrap().join("\n");
        assert!(
            recorded.contains("Host: table.example:9000"),
            "proxy must keep the client Host, got {recorded}"
        );
        assert!(
            !recorded.contains(&format!("Host: 127.0.0.1:{upstream}")),
            "{recorded}"
        );
    }

    #[test]
    fn an_https_table_upstream_does_not_forward_secrets_in_plaintext() {
        let (upstream, seen) = start_upstream();
        let (port, _) = start(HostConfig {
            table_upstream: format!("https://127.0.0.1:{upstream}"),
            ..HostConfig::default()
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let _ = stream.write_all(
            b"GET /library HTTP/1.1\r\nHost: table.example:9000\r\nAuthorization: Bearer table-secret\r\nCookie: dm_token=join-secret\r\n\r\n",
        );
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        thread::sleep(Duration::from_millis(50));
        let recorded = seen.lock().unwrap().join("\n");
        assert!(
            !recorded.contains("table-secret") && !recorded.contains("join-secret"),
            "an HTTPS table upstream must not receive secrets in plaintext: {recorded}"
        );
        assert!(
            !buf.contains("UPSTREAM"),
            "plaintext HTTPS downgrade must not succeed: {buf}"
        );
    }

    fn start_keepalive_upstream() -> u16 {
        let listener = listen("127.0.0.1", 0).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    continue;
                };
                thread::spawn(move || {
                    let mut buf = vec![0u8; 8192];
                    let _ = stream.read(&mut buf);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: keep-alive\r\n\r\nKEEPALIVE-BODY!!",
                    );
                    thread::sleep(Duration::from_secs(30));
                });
            }
        });
        thread::sleep(Duration::from_millis(20));
        port
    }

    #[test]
    fn a_keepalive_table_upstream_still_returns_the_complete_response() {
        let upstream = start_keepalive_upstream();
        let (port, _) = start(HostConfig {
            table_upstream: format!("127.0.0.1:{upstream}"),
            ..HostConfig::default()
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .write_all(b"GET /library HTTP/1.1\r\nHost: table.example:9000\r\n\r\n")
            .unwrap();
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        assert!(
            buf.contains("KEEPALIVE-BODY!!"),
            "a keep-alive table upstream must still deliver the complete response: {buf}"
        );
    }

    #[test]
    fn a_dripping_client_does_not_hold_a_connection_slot() {
        let (port, _) = start(HostConfig::default());
        let mut drip = TcpStream::connect(("127.0.0.1", port)).unwrap();
        drip.set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        drip.write_all(b"G").unwrap();
        let started = Instant::now();
        let mut closed = false;
        while started.elapsed() < Duration::from_secs(12) {
            thread::sleep(Duration::from_millis(400));
            if drip.write_all(b"E").is_err() {
                closed = true;
                break;
            }
        }
        assert!(
            closed,
            "a client that drips header bytes must lose its slot when the request deadline passes"
        );
        let reply = call(port, "GET /api/join HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(
            reply.contains("HTTP/1.1"),
            "the host must still answer after a dripping client is dropped: {reply}"
        );
    }

    #[test]
    fn an_unsigned_object_put_is_refused_before_the_body_is_read() {
        let (port, _) = start(HostConfig::default());
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
            .write_all(
                b"PUT /object/submissions/seller-1/x/package.zip HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 5000000\r\n\r\n",
            )
            .unwrap();
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        assert!(
            buf.contains("403"),
            "an unsigned object write must be refused before the body is buffered: {buf}"
        );
    }

    #[test]
    fn a_progressing_object_upload_can_outlast_one_minute() {
        let (port, host) = start(HostConfig::default());
        let now = now_secs();
        let key = "submissions/seller-1/slow/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let body = vec![b'z'; 3 * 1024 * 1024];
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(
                format!(
                    "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        let started = Instant::now();
        let mut sent = 0;
        while sent < body.len() {
            let end = (sent + 48 * 1024).min(body.len());
            stream.write_all(&body[sent..end]).unwrap_or_else(|err| {
                panic!("a progressing upload must stay open past one minute: {err}");
            });
            sent = end;
            if sent < body.len() {
                thread::sleep(Duration::from_millis(1100));
            }
        }
        assert!(
            started.elapsed() > Duration::from_secs(60),
            "the upload must keep sending past the one-minute body deadline"
        );
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        let stored = host
            .lock()
            .unwrap()
            .platform_state
            .get("objects")
            .and_then(|objects| objects.get(key))
            .and_then(Value::as_str)
            .and_then(b64_decode);
        assert!(
            buf.contains("200") || buf.contains("stored"),
            "a progressing upload slower than one minute must still store: {buf}"
        );
        assert_eq!(stored.as_deref(), Some(body.as_slice()));
    }

    #[test]
    fn a_declared_json_length_does_not_extend_the_body_deadline() {
        let (port, _) = start(HostConfig::default());
        let mut drip = TcpStream::connect(("127.0.0.1", port)).unwrap();
        drip.set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        drip.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        drip.write_all(
            b"POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 3145728\r\n\r\n",
        )
        .unwrap();
        drip.write_all(b"{").unwrap();
        let started = Instant::now();
        let mut closed = false;
        while started.elapsed() < Duration::from_secs(62) {
            thread::sleep(Duration::from_secs(8));
            if drip.write_all(b" ").is_err() {
                closed = true;
                break;
            }
        }
        if !closed {
            closed = peer_released(&mut drip);
        }
        assert!(
            closed,
            "an unauthenticated JSON body must lose its slot when the one-minute deadline passes"
        );
        let reply = call(port, "GET /api/join HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(
            reply.contains("HTTP/1.1"),
            "the host must still answer after a declared JSON length is dropped: {reply}"
        );
    }

    #[test]
    fn a_progressing_proxied_object_upload_can_outlast_one_minute() {
        let upstream = start_body_upstream();
        let (port, _) = start(HostConfig {
            table_upstream: format!("127.0.0.1:{upstream}"),
            ..HostConfig::default()
        });
        let now = now_secs();
        let key = "submissions/seller-1/slow/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let body = vec![b'z'; 3 * 1024 * 1024];
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(
                format!(
                    "PUT /api/object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        send_progressing_body(&mut stream, &body);
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        assert!(
            buf.contains("200") && buf.contains("UPSTREAM"),
            "a signed proxied package upload slower than one minute must still reach the table: {buf}"
        );
    }

    #[test]
    fn a_progressing_proxied_portrait_upload_can_outlast_one_minute() {
        let upstream = start_body_upstream();
        let (port, _) = start(HostConfig {
            table_upstream: format!("127.0.0.1:{upstream}"),
            token: "host-token".into(),
            ..HostConfig::default()
        });
        let body = vec![b'p'; 3 * 1024 * 1024];
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(
                format!(
                    "POST /api/portraits?name=hero.png HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: dm_token=host-token\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        send_progressing_body(&mut stream, &body);
        let mut buf = String::new();
        let _ = stream.read_to_string(&mut buf);
        assert!(
            buf.contains("200") && buf.contains("UPSTREAM"),
            "an authorised portrait upload slower than one minute must still reach the table: {buf}"
        );
    }

    #[test]
    fn root_social_sync_is_not_proxied_to_the_table() {
        let (upstream, seen) = start_upstream();
        let (port, host) = start(HostConfig {
            table_upstream: format!("127.0.0.1:{upstream}"),
            schedule_secret: "schedule-secret".into(),
            ..HostConfig::default()
        });
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "social_accounts": {
                    "bluesky": {"platform": "bluesky", "handle": "enedi.bsky.social", "enabled": true}
                },
                "posts": {}
            });
        }
        let proxied = call(port, "GET /library HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(proxied.contains("UPSTREAM"), "{proxied}");
        let synced = call(
            port,
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nx-neon-trigger-invocation-id: tick-ok\r\nx-enedi-schedule-secret: schedule-secret\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(
            !synced.contains("UPSTREAM"),
            "POST / must stay on the social handler: {synced}"
        );
        assert!(
            synced.contains("200") || synced.contains("report"),
            "{synced}"
        );
        let recorded = seen.lock().unwrap().clone();
        assert!(
            recorded.iter().any(|row| row.starts_with("GET /library")),
            "{recorded:?}"
        );
        assert!(
            recorded.iter().all(|row| !row.starts_with("POST / ")),
            "POST / was forwarded to the table: {recorded:?}"
        );
    }

    fn temp_state_path() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("enedi-host-{}", random_secret()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("platform-host.json")
    }

    fn postgres_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    #[test]
    fn leftover_tmp_state_is_loaded_when_the_live_file_is_gone() {
        let state_path = temp_state_path();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::write(&tmp, json!({"objects": {"keep.png": "YQ=="}}).to_string()).unwrap();
        let host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert_eq!(
            host.platform_state["objects"]["keep.png"], "YQ==",
            "a leftover .tmp store must reload when the live file is missing"
        );
    }

    #[test]
    fn persist_does_not_delete_the_live_state_file() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let mut host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "next.png": "Yg=="}});
        let blocked = state_path.with_extension("json.blocked");
        std::fs::rename(&state_path, &blocked).unwrap();
        std::fs::create_dir(&state_path).unwrap();
        let previous = json!({"objects": {"keep.png": "YQ=="}});
        let _ = host.persist(&previous);
        let live_exists = state_path.exists();
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            live_exists,
            "persist must not delete the live state path when rename fails"
        );
    }

    #[test]
    fn an_unreadable_store_refuses_writes() {
        let state_path = temp_state_path();
        std::fs::write(&state_path, "{not-json").unwrap();
        let (port, host) = start(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let now = now_secs();
        let key = "submissions/seller-1/x/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let written = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        let stored = host
            .lock()
            .unwrap()
            .platform_state
            .get("objects")
            .cloned()
            .unwrap_or(json!({}));
        let file = std::fs::read_to_string(&state_path).unwrap_or_default();
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            written.contains("503") || written.contains("500"),
            "an unreadable store must refuse the write: {written}"
        );
        assert_eq!(stored, json!({}));
        assert_eq!(file, "{not-json");
    }

    #[test]
    fn a_failed_database_load_does_not_overwrite_the_snapshot() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.png\":\"YQ==\"},\"entitlements\":{\"buyer-1:fog-chapel\":{\"item\":\"fog-chapel\"}}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        client
            .batch_execute("alter table platform_secrets rename to platform_secrets_hidden")
            .expect("hide snapshot table");
        let (port, _) = start(HostConfig {
            database_url: url.clone(),
            ..HostConfig::default()
        });
        client
            .batch_execute("alter table platform_secrets_hidden rename to platform_secrets")
            .expect("restore snapshot table");
        let now = now_secs();
        let key = "submissions/seller-1/x/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let _ = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        let rows = client
            .query(
                "select value from platform_secrets where key = 'enedi_host_state'",
                &[],
            )
            .expect("snapshot row");
        let raw: String = rows[0].get("value");
        let saved: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            saved["objects"]["keep.png"], "YQ==",
            "a failed startup load must not persist fallback state over the snapshot: {saved}"
        );
        assert_eq!(
            saved["entitlements"]["buyer-1:fog-chapel"]["item"],
            "fog-chapel"
        );
    }

    #[test]
    fn leftover_tmp_is_loaded_when_the_live_file_is_older() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::write(
            &tmp,
            json!({"objects": {"keep.png": "YQ==", "next.png": "Yg=="}}).to_string(),
        )
        .unwrap();
        let host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert_eq!(
            host.platform_state["objects"]["next.png"], "Yg==",
            "a leftover .tmp store must reload even when the older live file still exists"
        );
    }

    #[test]
    fn a_failed_replace_does_not_acknowledge_the_write() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::create_dir(&tmp).unwrap();
        let (port, _) = start(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let now = now_secs();
        let key = "submissions/seller-1/x/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let written = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            written.contains("503") || written.contains("500"),
            "a failed persist must not acknowledge the write: {written}"
        );
        assert!(
            live.contains("keep.png") && !live.contains("replaced"),
            "the live file must keep the previous snapshot: {live}"
        );
        assert_eq!(
            restarted.platform_state["objects"]["keep.png"], "YQ==",
            "restart must not drop the previous snapshot after a failed replace"
        );
        assert!(
            restarted.platform_state["objects"].get(key).is_none(),
            "restart must not invent the unacknowledged object"
        );
    }

    #[test]
    fn an_object_read_retries_the_database_after_a_failed_load() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.zip\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        client
            .batch_execute("alter table platform_secrets rename to platform_secrets_hidden")
            .expect("hide snapshot table");
        let (port, _) = start(HostConfig {
            database_url: url.clone(),
            ..HostConfig::default()
        });
        client
            .batch_execute("alter table platform_secrets_hidden rename to platform_secrets")
            .expect("restore snapshot table");
        let now = now_secs();
        let key = "keep.zip";
        let download =
            crate::platform::sign_object_url(b"enedi-local-signing-secret", key, now + 600);
        let query = download.split_once('?').unwrap().1;
        let read = call(
            port,
            &format!("GET /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        );
        assert!(
            read.contains("200") && read.contains("\r\n\r\na"),
            "an object read must reload the database after a failed startup load: {read}"
        );
    }

    #[test]
    fn a_recovered_tmp_snapshot_survives_a_later_failed_persist() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::write(
            &tmp,
            json!({"objects": {"keep.png": "YQ==", "next.png": "Yg=="}}).to_string(),
        )
        .unwrap();
        let mut host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        assert_eq!(host.platform_state["objects"]["next.png"], "Yg==");
        if std::path::Path::new(&tmp).is_file() {
            std::fs::rename(&tmp, format!("{tmp}.saved")).unwrap();
        }
        std::fs::create_dir(&tmp).unwrap();
        let previous = host.platform_state.clone();
        host.platform_state =
            json!({"objects": {"keep.png": "YQ==", "next.png": "Yg==", "later.png": "Yw=="}});
        let failed = host.persist(&previous).is_err();
        if std::path::Path::new(&tmp).is_dir() {
            std::fs::remove_dir(&tmp).unwrap();
        }
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "the later persist must fail when the temp path is blocked"
        );
        assert_eq!(
            restarted.platform_state["objects"]["next.png"], "Yg==",
            "a recovered snapshot must survive a later failed persist"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("later.png")
                .is_none(),
            "the unacknowledged later write must not appear after restart"
        );
    }

    #[test]
    fn an_unsigned_object_read_does_not_reload_the_database() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.zip\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        client
            .batch_execute("alter table platform_secrets rename to platform_secrets_hidden")
            .expect("hide snapshot table");
        let (port, host) = start(HostConfig {
            database_url: url.clone(),
            ..HostConfig::default()
        });
        client
            .batch_execute("alter table platform_secrets_hidden rename to platform_secrets")
            .expect("restore snapshot table");
        let unsigned = call(
            port,
            "GET /object/keep.zip HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        );
        let loaded = host.lock().unwrap().platform_state.clone();
        assert!(unsigned.contains("403"), "{unsigned}");
        assert!(
            loaded
                .get("objects")
                .and_then(|objects| objects.get("keep.zip"))
                .is_none(),
            "an unsigned object read must not reload the database: {loaded}"
        );
        let now = now_secs();
        let download =
            crate::platform::sign_object_url(b"enedi-local-signing-secret", "keep.zip", now + 600);
        let query = download.split_once('?').unwrap().1;
        let read = call(
            port,
            &format!("GET /object/keep.zip?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        );
        assert!(
            read.contains("200") && read.contains("\r\n\r\na"),
            "a signed object read must still reload the recovered database: {read}"
        );
    }

    #[test]
    fn a_failed_file_persist_does_not_leave_database_changes() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.png\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::create_dir(&tmp).unwrap();
        let (port, _) = start(HostConfig {
            database_url: url.clone(),
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let now = now_secs();
        let key = "submissions/seller-1/x/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let written = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        let rows = client
            .query(
                "select value from platform_secrets where key = 'enedi_host_state'",
                &[],
            )
            .expect("snapshot row");
        let raw: String = rows[0].get("value");
        let saved: Value = serde_json::from_str(&raw).unwrap();
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            written.contains("503") || written.contains("500"),
            "a failed file persist must not acknowledge the write: {written}"
        );
        assert_eq!(
            saved["objects"]["keep.png"], "YQ==",
            "a rejected write must not remain in the database: {saved}"
        );
        assert!(
            saved["objects"].get(key).is_none(),
            "a rejected object write must not reappear from the database: {saved}"
        );
    }

    #[test]
    fn a_failed_replace_does_not_promote_the_rejected_snapshot() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let mut host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let previous = host.platform_state.clone();
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "rejected.png": "Yg=="}});
        let blocked = state_path.with_extension("json.blocked");
        std::fs::rename(&state_path, &blocked).unwrap();
        std::fs::create_dir(&state_path).unwrap();
        let bak = format!("{}.bak", state_path.display());
        std::fs::create_dir(&bak).unwrap();
        std::fs::write(format!("{bak}/hold"), "x").unwrap();
        let failed = host.persist(&previous).is_err();
        let tmp = format!("{}.tmp", state_path.display());
        let tmp_left = std::path::Path::new(&tmp).exists();
        let _ = std::fs::remove_dir_all(&state_path);
        std::fs::rename(&blocked, &state_path).unwrap();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "persist must fail when replace cannot install the temp file"
        );
        assert!(
            !tmp_left,
            "a rejected persist must not leave a readable .tmp snapshot"
        );
        assert_eq!(
            restarted.platform_state["objects"]["keep.png"], "YQ==",
            "restart must keep the previous live snapshot"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("rejected.png")
                .is_none(),
            "restart must not promote a rejected snapshot"
        );
    }

    #[test]
    fn a_stale_tmp_does_not_outrank_a_newer_live_file() {
        let state_path = temp_state_path();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::write(&tmp, json!({"objects": {"keep.png": "YQ=="}}).to_string()).unwrap();
        let stale = SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(30))
            .unwrap();
        // Windows SetFileTime needs write access; File::open is read-only there.
        std::fs::File::options()
            .write(true)
            .open(&tmp)
            .unwrap()
            .set_modified(stale)
            .unwrap();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ==", "next.png": "Yg=="}}).to_string(),
        )
        .unwrap();
        let host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert_eq!(
            host.platform_state["objects"]["next.png"], "Yg==",
            "a newer live snapshot must outrank a stale .tmp recovery file"
        );
    }

    #[test]
    fn a_database_connect_failure_restores_the_previous_file() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.png\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        let mut host = Host::new(HostConfig {
            database_url: url,
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let previous = host.platform_state.clone();
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "rejected.png": "Yg=="}});
        host.config.database_url =
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql-missing&sslmode=disable".into();
        let failed = host.persist(&previous).is_err();
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "persist must fail when the database cannot be opened"
        );
        assert!(
            live.contains("keep.png") && !live.contains("rejected.png"),
            "a connect failure must restore the previous file snapshot: {live}"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("rejected.png")
                .is_none(),
            "restart must not reload a write that failed to reach the database"
        );
    }

    struct FailFileRestore;

    impl FailFileRestore {
        fn arm() -> Self {
            FAIL_FILE_RESTORE.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for FailFileRestore {
        fn drop(&mut self) {
            FAIL_FILE_RESTORE.with(|flag| flag.set(false));
        }
    }

    struct FailRecoveryTmp;

    impl FailRecoveryTmp {
        fn arm() -> Self {
            FAIL_RECOVERY_TMP.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for FailRecoveryTmp {
        fn drop(&mut self) {
            FAIL_RECOVERY_TMP.with(|flag| flag.set(false));
        }
    }

    struct FailLiveRemove;

    impl FailLiveRemove {
        fn arm() -> Self {
            FAIL_LIVE_REMOVE.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for FailLiveRemove {
        fn drop(&mut self) {
            FAIL_LIVE_REMOVE.with(|flag| flag.set(false));
        }
    }

    fn bak_recovery_host() -> Option<(std::path::PathBuf, Host, Value)> {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return None;
        };
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.png\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        let host = Host::new(HostConfig {
            database_url: url,
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let previous = host.platform_state.clone();
        Some((state_path, host, previous))
    }

    #[test]
    fn a_failed_restore_does_not_keep_the_rejected_snapshot() {
        let _guard = postgres_guard();
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql&sslmode=disable".into()
        });
        let Ok(mut client) = crate::platform::neon::connect(&url) else {
            return;
        };
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        client
            .batch_execute(
                "create table if not exists platform_secrets (
                    key text primary key,
                    value text not null,
                    updated_at timestamptz not null default now()
                 );
                 insert into platform_secrets (key, value) values (
                    'enedi_host_state',
                    '{\"objects\":{\"keep.png\":\"YQ==\"}}'
                 )
                 on conflict (key) do update set value = excluded.value;",
            )
            .expect("snapshot table");
        let mut host = Host::new(HostConfig {
            database_url: url,
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let previous = host.platform_state.clone();
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "rejected.png": "Yg=="}});
        host.config.database_url =
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql-missing&sslmode=disable".into();
        let failed = {
            let _fail = FailFileRestore::arm();
            host.persist(&previous).is_err()
        };
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let tmp =
            std::fs::read_to_string(format!("{}.tmp", state_path.display())).unwrap_or_default();
        let bak =
            std::fs::read_to_string(format!("{}.bak", state_path.display())).unwrap_or_default();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "persist must fail when the database cannot be opened"
        );
        assert!(
            !live.contains("rejected.png")
                || tmp.contains("keep.png")
                || bak.contains("keep.png"),
            "a failed restore must not leave only the rejected snapshot: live={live} tmp={tmp} bak={bak}"
        );
        assert_eq!(
            restarted.platform_state["objects"]["keep.png"], "YQ==",
            "restart must keep the previous snapshot after a failed restore"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("rejected.png")
                .is_none(),
            "restart must not load a write whose restore failed"
        );
    }

    #[test]
    fn a_failed_live_delete_still_loads_the_backup_snapshot() {
        let _guard = postgres_guard();
        let Some((state_path, mut host, previous)) = bak_recovery_host() else {
            return;
        };
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "rejected.png": "Yg=="}});
        host.config.database_url =
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql-missing&sslmode=disable".into();
        let failed = {
            let _restore = FailFileRestore::arm();
            let _tmp = FailRecoveryTmp::arm();
            let _live = FailLiveRemove::arm();
            host.persist(&previous).is_err()
        };
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let bak =
            std::fs::read_to_string(format!("{}.bak", state_path.display())).unwrap_or_default();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "persist must fail when the database cannot be opened"
        );
        assert!(
            live.contains("rejected.png"),
            "this regression keeps the rejected live file in place: {live}"
        );
        assert!(
            bak.contains("keep.png") && !bak.contains("rejected.png"),
            "recovery must still write the previous snapshot to .bak: {bak}"
        );
        assert_eq!(
            restarted.platform_state["objects"]["keep.png"], "YQ==",
            "restart must load .bak when the rejected live file could not be deleted"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("rejected.png")
                .is_none(),
            "a leftover rejected live file must not outrank the backup snapshot"
        );
    }

    #[test]
    fn a_stale_next_does_not_outrank_the_backup_snapshot() {
        let _guard = postgres_guard();
        let Some((state_path, mut host, previous)) = bak_recovery_host() else {
            return;
        };
        let next = format!("{}.next", state_path.display());
        std::fs::write(&next, json!({"objects": {"stale.png": "Yw=="}}).to_string()).unwrap();
        let stale = SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(30))
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&next)
            .unwrap()
            .set_modified(stale)
            .unwrap();
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "rejected.png": "Yg=="}});
        host.config.database_url =
            "postgresql://ubuntu@/postgres?host=/var/run/postgresql-missing&sslmode=disable".into();
        let failed = {
            let _restore = FailFileRestore::arm();
            let _tmp = FailRecoveryTmp::arm();
            host.persist(&previous).is_err()
        };
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            failed,
            "persist must fail when the database cannot be opened"
        );
        assert_eq!(
            restarted.platform_state["objects"]["keep.png"], "YQ==",
            "restart must keep the backup snapshot after live-file recovery"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("stale.png")
                .is_none(),
            "a stale .next recovery file must not outrank .bak"
        );
        assert!(
            restarted.platform_state["objects"]
                .get("rejected.png")
                .is_none(),
            "restart must not load the rejected write"
        );
    }

    #[test]
    fn promoting_backup_does_not_delete_the_previous_snapshot() {
        let state_path = temp_state_path();
        let bak = format!("{}.bak", state_path.display());
        std::fs::write(&bak, json!({"objects": {"keep.png": "YQ=="}}).to_string()).unwrap();
        std::fs::create_dir(&state_path).unwrap();
        let host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let bak_left = std::fs::read_to_string(&bak).unwrap_or_default();
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert_eq!(
            host.platform_state["objects"]["keep.png"], "YQ==",
            "startup must keep the backup snapshot when the live path cannot be replaced in one rename"
        );
        assert!(
            bak_left.contains("keep.png") || live.contains("keep.png"),
            "promotion must not delete the backup snapshot: bak={bak_left} live={live}"
        );
    }

    #[test]
    fn an_equal_timestamp_backup_does_not_outrank_the_live_file() {
        let state_path = temp_state_path();
        let bak = format!("{}.bak", state_path.display());
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ==", "next.png": "Yg=="}}).to_string(),
        )
        .unwrap();
        std::fs::write(&bak, json!({"objects": {"keep.png": "YQ=="}}).to_string()).unwrap();
        let stamp = SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(5))
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&state_path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&bak)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        let host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert_eq!(
            host.platform_state["objects"]["next.png"], "Yg==",
            "an equal-timestamp backup must not roll back the live snapshot"
        );
    }

    #[test]
    fn a_later_persist_is_not_rolled_back_by_a_future_backup() {
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let mut host = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let bak = format!("{}.bak", state_path.display());
        std::fs::write(&bak, json!({"objects": {"keep.png": "YQ=="}}).to_string()).unwrap();
        let future = SystemTime::now()
            .checked_add(std::time::Duration::from_secs(1))
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&bak)
            .unwrap()
            .set_modified(future)
            .unwrap();
        host.platform_state = json!({"objects": {"keep.png": "YQ==", "later.png": "Yg=="}});
        let previous = json!({"objects": {"keep.png": "YQ=="}});
        host.persist(&previous)
            .expect("a later persist must acknowledge the write");
        let live = std::fs::read_to_string(&state_path).unwrap_or_default();
        let restarted = Host::new(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            live.contains("later.png"),
            "the acknowledged write must reach the live file: {live}"
        );
        assert_eq!(
            restarted.platform_state["objects"]["later.png"], "Yg==",
            "restart must keep a write acknowledged after recovery stamped .bak into the future"
        );
    }

    #[test]
    fn platform_state_defaults_to_userprofile_when_home_is_unset() {
        let path = default_platform_state_path(None, None, Some(r"C:\Users\ada")).unwrap();
        let expected = std::path::Path::new(r"C:\Users\ada")
            .join(".enedi")
            .join("platform-host.json");
        assert_eq!(path, expected.to_string_lossy());
        assert!(!path.starts_with('.'), "{path}");
    }

    #[test]
    fn platform_state_prefers_home_over_userprofile() {
        let path =
            default_platform_state_path(None, Some("/home/ada"), Some(r"C:\Users\ada")).unwrap();
        let expected = std::path::Path::new("/home/ada")
            .join(".enedi")
            .join("platform-host.json");
        assert_eq!(path, expected.to_string_lossy());
    }

    #[test]
    fn platform_state_refuses_a_working_directory_fallback() {
        assert!(default_platform_state_path(None, None, None).is_err());
        assert!(default_platform_state_path(Some(""), Some("  "), Some("")).is_err());
    }

    #[test]
    fn platform_state_keeps_an_explicit_path() {
        assert_eq!(
            default_platform_state_path(Some("/tmp/custom.json"), None, None).unwrap(),
            "/tmp/custom.json"
        );
    }

    fn s3_env_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn set_s3_env(endpoint: &str) {
        std::env::set_var("SHOP_BUCKET", "shop");
        std::env::set_var("AWS_ACCESS_KEY_ID", "AKIAEXAMPLE");
        std::env::set_var("AWS_SECRET_ACCESS_KEY", "s3-secret");
        std::env::set_var("AWS_ENDPOINT_URL_S3", endpoint);
        std::env::set_var("AWS_REGION", "us-east-1");
    }

    fn clear_s3_env() {
        for key in [
            "SHOP_BUCKET",
            "AWS_ACCESS_KEY_ID",
            "AWS_SECRET_ACCESS_KEY",
            "AWS_ENDPOINT_URL_S3",
            "AWS_REGION",
        ] {
            std::env::remove_var(key);
        }
    }

    type FakeS3Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

    fn start_fake_s3(fail_put: bool) -> (u16, FakeS3Objects) {
        let listener = listen("127.0.0.1", 0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let objects = Arc::new(Mutex::new(BTreeMap::new()));
        let stored = Arc::clone(&objects);
        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else { continue };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let header_end = buf
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|i| i + 4)
                    .unwrap_or(buf.len());
                let head = String::from_utf8_lossy(&buf[..header_end]);
                let mut lines = head.lines();
                let request = lines.next().unwrap_or("");
                let mut parts = request.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("").to_string();
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                let mut body = buf[header_end..].to_vec();
                while body.len() < length {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&tmp[..n]);
                }
                if method == "PUT" {
                    if fail_put {
                        let _ = stream.write_all(
                            b"HTTP/1.1 500 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    } else {
                        stored.lock().unwrap().insert(path.clone(), body);
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                } else if let Some(bytes) = stored.lock().unwrap().get(&path).cloned() {
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    );
                    let _ = stream.write_all(reply.as_bytes());
                    let _ = stream.write_all(&bytes);
                } else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
        thread::sleep(Duration::from_millis(20));
        (port, objects)
    }

    #[test]
    fn s3_start_keeps_the_package_upload_on_the_host() {
        let _guard = s3_env_guard();
        let (s3_port, _) = start_fake_s3(false);
        set_s3_env(&format!("http://127.0.0.1:{s3_port}"));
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
        let token = seller_token("seller-1");
        let body = start_body("fog-chapel", "Fog chapel");
        let started = call(
            port,
            &format!(
                "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        clear_s3_env();
        assert!(started.contains("/object/"), "{started}");
        assert!(
            !started.contains(&format!("127.0.0.1:{s3_port}")),
            "a package upload must stay on the host so finish can read local bytes: {started}"
        );
        let upload = started
            .split("\"upload_url\":\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or("");
        let path = upload.split("/object/").nth(1).unwrap_or("");
        let put = call(
            port,
            &format!(
                "PUT /object/{path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 12\r\n\r\npackage-byte"
            ),
        );
        assert!(put.contains("200") || put.contains("stored"), "{put}");
        let state = host.lock().unwrap().platform_state.clone();
        let key = path.split('?').next().unwrap_or("");
        assert!(
            state["objects"].get(key).is_some(),
            "finish reads local objects, so the host upload must store the package: {state}"
        );
    }

    #[test]
    fn a_cover_download_keeps_the_image_content_type() {
        let (port, host) = start(HostConfig::default());
        let key = "submissions/seller-1/x/cover.png";
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({"objects": {key: b64_encode(b"png-bytes")}});
        }
        let download =
            crate::platform::sign_object_url(b"enedi-local-signing-secret", key, now_secs() + 600);
        let query = download.split_once('?').unwrap().1;
        let read = call(
            port,
            &format!("GET /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        );
        assert!(read.contains("200"), "{read}");
        assert!(
            read.to_ascii_lowercase()
                .contains("content-type: image/png"),
            "{read}"
        );
        assert!(read.contains("png-bytes"), "{read}");
    }

    #[test]
    fn a_short_object_body_does_not_replace_a_complete_draft() {
        let (port, host) = start(HostConfig::default());
        let key = "submissions/seller-1/x/package.zip";
        {
            let mut host = host.lock().unwrap();
            host.platform_state = json!({
                "submissions": {
                    "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee": {
                        "status": "draft",
                        "package_key": key
                    }
                },
                "objects": {key: b64_encode(b"complete")}
            });
        }
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now_secs() + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(
                format!(
                    "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nzip!"
                )
                .as_bytes(),
            )
            .unwrap();
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        assert!(reply.contains("400"), "{reply}");
        assert!(reply.contains("incomplete"), "{reply}");
        let stored = host.lock().unwrap().platform_state["objects"][key]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(stored, b64_encode(b"complete"));
    }

    #[test]
    fn a_failed_s3_put_does_not_rewrite_download_urls_to_the_bucket() {
        let _guard = s3_env_guard();
        let (s3_port, _) = start_fake_s3(true);
        set_s3_env(&format!("http://127.0.0.1:{s3_port}"));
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
        let token = seller_token("seller-1");
        let body = start_body("fog-chapel", "Fog chapel");
        let started = call(
            port,
            &format!(
                "POST /submit/start HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        let upload = started
            .split("\"upload_url\":\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or("");
        let path = upload.split("/object/").nth(1).unwrap_or("");
        let put = call(
            port,
            &format!(
                "PUT /object/{path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 12\r\n\r\npackage-byte"
            ),
        );
        let id = started
            .split("\"id\":\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or("");
        let download_body = json!({"id": id}).to_string();
        let downloaded = call(
            port,
            &format!(
                "POST /download HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{download_body}",
                download_body.len()
            ),
        );
        clear_s3_env();
        assert!(put.contains("200") || put.contains("stored"), "{put}");
        assert!(downloaded.contains("/object/"), "{downloaded}");
        assert!(
            !downloaded.contains(&format!("127.0.0.1:{s3_port}")),
            "a failed bucket write must not mint an S3 download URL: {downloaded}"
        );
        let key = path.split('?').next().unwrap_or("");
        let download =
            crate::platform::sign_object_url(b"enedi-local-signing-secret", key, now_secs() + 600);
        let get_query = download.split_once('?').unwrap().1;
        let read = call(
            port,
            &format!("GET /object/{key}?{get_query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        );
        assert!(read.contains("package-byte"), "{read}");
    }

    #[test]
    fn a_rolled_back_object_write_does_not_remain_in_s3() {
        let _guard = s3_env_guard();
        let (s3_port, stored) = start_fake_s3(false);
        set_s3_env(&format!("http://127.0.0.1:{s3_port}"));
        let state_path = temp_state_path();
        std::fs::write(
            &state_path,
            json!({"objects": {"keep.png": "YQ=="}}).to_string(),
        )
        .unwrap();
        let tmp = format!("{}.tmp", state_path.display());
        std::fs::create_dir(&tmp).unwrap();
        let (port, _) = start(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        });
        let key = "submissions/seller-1/x/package.zip";
        let upload = crate::platform::sign_object_url_for(
            b"enedi-local-signing-secret",
            key,
            now_secs() + 600,
            "PUT",
        );
        let query = upload.split_once('?').unwrap().1;
        let written = call(
            port,
            &format!(
                "PUT /object/{key}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 8\r\n\r\nreplaced"
            ),
        );
        clear_s3_env();
        let leftover = stored.lock().unwrap().clone();
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
        assert!(
            written.contains("503") || written.contains("500"),
            "{written}"
        );
        assert!(
            leftover.keys().all(|path| !path.contains("package.zip")),
            "a rolled-back persist must not leave the object in the bucket: {leftover:?}"
        );
    }

    fn post_json(port: u16, token: &str, path: &str, body: &Value) -> Value {
        let body = body.to_string();
        let reply = call(
            port,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    fn package(item: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let manifest = json!({"kind": "scenario", "item_id": item, "main": "scenario.yaml"});
        for (name, text) in [
            ("enedi.json", manifest.to_string()),
            ("scenario.yaml", "id: fog\ndescription: The lantern keeper of the fog chapel hums an old song on the steps.\n".into()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// Start a submission and put its package on the host.
    fn upload(port: u16, token: &str, item: &str, bytes: &[u8]) -> String {
        let started = post_json(
            port,
            token,
            "/submit/start",
            &json!({
                "kind": "scenario", "item_id": item, "title": item,
                "package": {"bytes": bytes.len(), "sha256": crate::library::sha256_hex(bytes)},
                "declarations": {"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true},
            }),
        );
        let put = ureq::put(started["upload_url"].as_str().unwrap())
            .send_bytes(bytes)
            .unwrap();
        assert_eq!(put.status(), 200);
        started["id"].as_str().unwrap().to_string()
    }

    fn kept_host(state_path: &std::path::Path) -> (u16, Arc<Mutex<Host>>) {
        std::fs::write(
            state_path,
            json!({"accounts": {"seller-1": {"name": "Ada", "email_verified": true}}}).to_string(),
        )
        .unwrap();
        start(HostConfig {
            state_path: state_path.to_string_lossy().into_owned(),
            ..HostConfig::default()
        })
    }

    #[test]
    fn package_bytes_stay_out_of_the_saved_state_and_wait_for_the_bucket() {
        let _guard = s3_env_guard();
        clear_s3_env();
        let state_path = temp_state_path();
        let folder = std::path::PathBuf::from(format!("{}.objects", state_path.display()));
        let (port, host) = kept_host(&state_path);
        let token = seller_token("seller-1");
        let bytes = package("fog");
        let id = upload(port, &token, "fog", &bytes);
        let sent = post_json(port, &token, "/submit/finish", &json!({"id": id}));
        assert_eq!(sent["status"], "pending", "{sent}");
        let state = host.lock().unwrap().platform_state.clone();
        assert!(!state.to_string().contains(&b64_encode(&bytes)));
        assert!(state["submissions"][&id]["submitted_at"].is_string());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        let link = |port| {
            post_json(port, &token, "/download", &json!({"id": id}))["url"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let fetch = |url: &str| {
            let mut got = Vec::new();
            let reply = ureq::get(url).call().unwrap();
            reply.into_reader().read_to_end(&mut got).unwrap();
            got
        };
        assert_eq!(fetch(&link(port)), bytes);

        // A bucket that refuses the upload leaves the link on this host.
        let (down, _) = start_fake_s3(true);
        set_s3_env(&format!("http://127.0.0.1:{down}"));
        assert_eq!(fetch(&link(port)), bytes);

        // Once it takes them, the bytes move there and the link follows.
        let (up, stored) = start_fake_s3(false);
        set_s3_env(&format!("http://127.0.0.1:{up}"));
        let moved = link(port);
        clear_s3_env();
        assert!(
            moved.starts_with(&format!("http://127.0.0.1:{up}/shop/")),
            "{moved}"
        );
        assert!(stored.lock().unwrap().values().any(|held| *held == bytes));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
    }

    #[test]
    fn the_ai_reviewer_reads_a_package_before_it_goes_to_review() {
        let _guard = s3_env_guard();
        clear_s3_env();
        let listener = listen("127.0.0.1", 0).unwrap();
        let address = listener.local_addr().unwrap();
        let (asked, questions) = std::sync::mpsc::channel();
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let request = read_request(&mut stream);
                asked.send(request).unwrap();
                let answer =
                    json!({"summary": "Fog.", "originality": "likely_copied", "quality": 2});
                let body = json!({"choices": [{"message": {"content": answer.to_string()}}]});
                let body = body.to_string();
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        std::env::set_var("SHOP_AI_KEY", "reviewer-key");
        std::env::set_var("SHOP_AI_BASE_URL", format!("http://{address}"));
        let state_path = temp_state_path();
        let (port, host) = kept_host(&state_path);
        let token = seller_token("seller-1");
        let id = upload(port, &token, "fog", &package("fog"));
        post_json(port, &token, "/submit/finish", &json!({"id": id}));
        // Sending it again asks nobody.
        post_json(port, &token, "/submit/finish", &json!({"id": id}));
        std::env::remove_var("SHOP_AI_KEY");
        std::env::remove_var("SHOP_AI_BASE_URL");
        let question = questions.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(questions.try_recv().is_err());
        assert!(question.contains("Bearer reviewer-key"));
        assert!(
            question.contains("The lantern keeper of the fog chapel"),
            "{question}"
        );
        let state = host.lock().unwrap().platform_state.clone();
        let check = &state["checks"][&id];
        assert_eq!(check["ai"]["model"], "gpt-5-mini", "{check}");
        assert!(check["flags"].to_string().contains("ai_copied"), "{check}");
        assert!(!state.to_string().contains("reviewer-key"));
        let _ = std::fs::remove_dir_all(state_path.parent().unwrap());
    }

    /// One whole request, head and body.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut held = Vec::new();
        let mut part = [0u8; 4096];
        loop {
            let read = stream.read(&mut part).unwrap_or(0);
            held.extend_from_slice(&part[..read]);
            let text = String::from_utf8_lossy(&held).into_owned();
            let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                head.lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse()
                            .ok()
                    })
                    .is_none_or(|length: usize| body.len() >= length)
            });
            if whole || read == 0 {
                return text;
            }
        }
    }
}
