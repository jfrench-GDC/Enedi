//! Stands between a page and its table. It notes each request, can lose one on the way, and adds the test's own
//! script to each page.

use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

/// One request that a page sent, and what came back.
#[derive(Debug, Clone, Default)]
pub struct Exchange {
    pub method: String,
    pub path: String,
    pub query: String,
    pub body: String,
    /// None until the reply starts, and for good when the request was lost.
    pub status: Option<u16>,
    pub reply: String,
    pub done: bool,
}

impl Exchange {
    pub fn ok(&self) -> bool {
        self.status.is_some_and(|s| (200..300).contains(&s))
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }

    pub fn answer(&self) -> Value {
        serde_json::from_str(&self.reply).unwrap_or_default()
    }
}

type Lose = Box<dyn FnMut(&Exchange) -> bool + Send>;

enum Source {
    Table(String),
    Folder(PathBuf),
}

struct Shared {
    source: Mutex<Source>,
    log: Mutex<Vec<Exchange>>,
    lose: Mutex<Option<Lose>>,
    /// Statuses to give to posts to a path, one after another.
    replies: Mutex<Option<(String, VecDeque<u16>)>>,
    closing: AtomicBool,
}

pub struct Relay {
    shared: Arc<Shared>,
    address: String,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

impl Relay {
    /// In front of a table's address.
    pub fn table(address: &str) -> Self {
        Self::start(Source::Table(address.into()))
    }

    /// Serves the files of a folder.
    pub fn folder(path: &Path) -> Self {
        Self::start(Source::Folder(path.into()))
    }

    pub(crate) fn plays_a_table(&self) -> bool {
        matches!(*hold(&self.shared.source), Source::Table(_))
    }

    fn start(source: Source) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("an address").to_string();
        let shared = Arc::new(Shared {
            source: Mutex::new(source),
            log: Mutex::default(),
            lose: Mutex::default(),
            replies: Mutex::default(),
            closing: AtomicBool::new(false),
        });
        let serving = shared.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if serving.closing.load(Ordering::Relaxed) {
                    break;
                }
                let shared = serving.clone();
                thread::spawn(move || {
                    let _ = answer(&shared, stream);
                });
            }
        });
        Relay { shared, address }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    /// The table came back at another address.
    pub fn moved(&self, address: &str) {
        *hold(&self.shared.source) = Source::Table(address.into());
    }

    pub fn log(&self) -> Vec<Exchange> {
        hold(&self.shared.log).clone()
    }

    /// Every request sent to this path so far, oldest first.
    pub fn sent(&self, path: &str) -> Vec<Exchange> {
        self.log()
            .into_iter()
            .filter(|e| e.method == "POST" && e.path == path)
            .collect()
    }

    /// Takes posts to this path itself, and answers them with these statuses in turn. A later one is not found.
    pub fn answer_posts(&self, path: &str, statuses: impl IntoIterator<Item = u16>) {
        *hold(&self.shared.replies) = Some((path.into(), statuses.into_iter().collect()));
    }

    /// Requests that this picks out never reach the table, and the page sees a failed connection.
    pub fn lose(&self, pick: impl FnMut(&Exchange) -> bool + Send + 'static) {
        *hold(&self.shared.lose) = Some(Box::new(pick));
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(&self.address);
    }
}

/// Keeps what a page would show or save, so a test can read it, and hands a page the files a person would pick.
const PAGE_SCRIPT: &str = r#"<script>(() => {
const seen = window.__test = { files: null, downloads: [], errors: [] };
// A size watcher that needs another frame is a notice of the browser's, not a fault.
addEventListener('error', (e) => {
  if (!String(e.message).startsWith('ResizeObserver loop')) seen.errors.push(String(e.message));
});
addEventListener('unhandledrejection', (e) => seen.errors.push(String(e.reason)));
const say = console.error.bind(console);
console.error = (...parts) => {
  const words = parts.map((p) => (p && p.stack) || String(p)).join(' ');
  if (words.includes('panicked')) seen.errors.push(words);
  say(...parts);
};
const give = (input) => {
  const chosen = new DataTransfer();
  for (const f of seen.files) {
    chosen.items.add(new File([Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0))], f.name, { type: f.type }));
  }
  seen.files = null;
  input.files = chosen.files;
  for (const name of ['input', 'change']) input.dispatchEvent(new Event(name, { bubbles: true }));
};
for (const name of ['click', 'showPicker']) {
  const real = HTMLInputElement.prototype[name];
  if (!real) continue;
  HTMLInputElement.prototype[name] = function () {
    if (this.type === 'file' && seen.files) setTimeout(() => give(this), 0);
    else real.call(this);
  };
}
const blobs = new Map();
const link = URL.createObjectURL.bind(URL);
URL.createObjectURL = (thing) => {
  const url = link(thing);
  blobs.set(url, thing);
  return url;
};
const open = HTMLAnchorElement.prototype.click;
HTMLAnchorElement.prototype.click = function () {
  const blob = this.hasAttribute('download') && blobs.get(this.href);
  if (blob) blob.text().then((text) => seen.downloads.push({ name: this.download, text }));
  open.call(this);
};
})()</script>"#;

fn invalid(what: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, what)
}

fn answer(shared: &Shared, stream: TcpStream) -> std::io::Result<()> {
    // A browser can open a connection early and never use it.
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut stream = stream;
    let mut first = String::new();
    if reader.read_line(&mut first)? == 0 {
        return Ok(());
    }
    let mut words = first.split_whitespace();
    let (Some(method), Some(target)) = (words.next(), words.next()) else {
        return Err(invalid("not a request"));
    };
    let (method, target) = (method.to_string(), target.to_string());
    let mut headers = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            break;
        }
        let name = line.split(':').next().unwrap_or("").to_ascii_lowercase();
        if name == "content-length" {
            length = line[name.len() + 1..]
                .trim()
                .parse()
                .map_err(|_| invalid("length"))?;
        }
        // One request a connection, and nothing compressed, so replies can be read here.
        if !["connection", "keep-alive", "accept-encoding"].contains(&name.as_str()) {
            headers.push_str(&line);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut exchange = Exchange {
        method: method.clone(),
        path: path.to_string(),
        query: query.to_string(),
        body: String::from_utf8_lossy(&body).into_owned(),
        ..Exchange::default()
    };
    let lost = hold(&shared.lose)
        .as_mut()
        .is_some_and(|pick| pick(&exchange));
    exchange.done = lost;
    let place = {
        let mut log = hold(&shared.log);
        log.push(exchange.clone());
        log.len() - 1
    };
    if lost {
        // Firefox sends a request again by itself when its connection drops. No browser follows this address.
        write!(stream, "HTTP/1.1 307 -\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return stream.shutdown(Shutdown::Write);
    }
    let given = match hold(&shared.replies).as_mut() {
        Some((at, statuses)) if method == "POST" && *at == exchange.path => {
            Some(statuses.pop_front().unwrap_or(404))
        }
        _ => None,
    };
    if let Some(status) = given {
        hold(&shared.log)[place].status = Some(status);
        write!(
            stream,
            "HTTP/1.1 {status} -\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )?;
        return stream.shutdown(Shutdown::Write);
    }
    let upstream = match &*hold(&shared.source) {
        Source::Table(address) => address.clone(),
        Source::Folder(folder) => {
            let (status, kind, mut bytes) = file(folder, &exchange.path);
            if kind.starts_with("text/html") {
                bytes = with_script(&String::from_utf8_lossy(&bytes)).into_bytes();
            }
            hold(&shared.log)[place].status = Some(status);
            write!(
                stream,
                "HTTP/1.1 {status} -\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                bytes.len()
            )?;
            return stream.write_all(&bytes);
        }
    };
    let mut table = TcpStream::connect(upstream)?;
    write!(
        table,
        "{method} {target} HTTP/1.1\r\n{headers}Connection: close\r\n\r\n"
    )?;
    table.write_all(&body)?;
    let mut from = BufReader::new(table);
    let mut head = String::new();
    from.read_line(&mut head)?;
    let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok());
    let mut page = false;
    loop {
        let mut line = String::new();
        if from.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        page |= lower.starts_with("content-type: text/html");
        if !lower.starts_with("connection:") {
            head.push_str(&line);
        }
    }
    hold(&shared.log)[place].status = status;
    if page {
        let mut html = String::new();
        from.read_to_string(&mut html)?;
        let whole = with_script(&html);
        let kept: String = head
            .split_inclusive('\n')
            .filter(|l| !l.to_ascii_lowercase().starts_with("content-length:"))
            .collect();
        write!(
            stream,
            "{kept}Content-Length: {}\r\nConnection: close\r\n\r\n{whole}",
            whole.len()
        )?;
        hold(&shared.log)[place].done = true;
        return Ok(());
    }
    write!(stream, "{head}Connection: close\r\n\r\n")?;
    let mut chunk = [0; 16 * 1024];
    let mut kept = Vec::new();
    loop {
        let read = from.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        stream.write_all(&chunk[..read])?;
        if method == "POST" && kept.len() < 1 << 20 {
            kept.extend_from_slice(&chunk[..read]);
        }
    }
    let mut log = hold(&shared.log);
    log[place].reply = String::from_utf8_lossy(&kept).into_owned();
    log[place].done = true;
    Ok(())
}

fn with_script(html: &str) -> String {
    html.replacen("<title>", &format!("{PAGE_SCRIPT}<title>"), 1)
}

fn file(folder: &Path, path: &str) -> (u16, &'static str, Vec<u8>) {
    let name = path.trim_start_matches('/');
    let name = if name.is_empty() { "index.html" } else { name };
    if name.split('/').any(|part| part == "..") {
        return (403, "text/plain", Vec::new());
    }
    let kind = match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" => "text/javascript",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    };
    match std::fs::read(folder.join(name)) {
        Ok(bytes) => (200, kind, bytes),
        Err(_) => (404, "text/plain", Vec::new()),
    }
}
