//! Starts a browser and speaks WebDriver to it.

use serde_json::{json, Value};
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Chromium,
    Firefox,
    Webkit,
}

/// Ends with the test, so nothing is left running.
pub(crate) struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The ports for drivers.
const FIRST: u16 = 15_000;
const COUNT: u32 = 15_000;

pub(crate) struct Driver {
    kind: Kind,
    address: String,
    session: String,
    _program: Running,
    _screen: Option<Running>,
}

/// The program that drives a browser: named by a variable, in a folder that GitHub's machines name, or on the path.
fn program(name: &str, variable: &str, folder: &str) -> PathBuf {
    if let Some(path) = env::var_os(variable) {
        return path.into();
    }
    match env::var_os(folder) {
        Some(folder) => PathBuf::from(folder).join(name),
        None => name.into(),
    }
}

/// A port for a driver to open a moment later. Between the two, the system may give a port that it chose itself to
/// somebody else, such as another test's relay, and this test would then talk to that one. So these come from below
/// the ports that systems hand out, and no two tests of a run are given the same one.
fn free_port() -> u16 {
    static GIVEN: AtomicU32 = AtomicU32::new(0);
    (0..COUNT)
        .map(|_| {
            let turn = GIVEN.fetch_add(1, Ordering::Relaxed);
            FIRST + (std::process::id().wrapping_mul(61).wrapping_add(turn) % COUNT) as u16
        })
        .find(|port| TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .expect("a free port")
}

/// WebKit has no headless mode here, so it gets a screen of its own that nobody sees.
fn screen() -> Option<(Running, String)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mut child = Command::new("Xvfb")
        .args([
            "-displayfd",
            "1",
            "-screen",
            "0",
            "1600x3000x24",
            "-nolisten",
            "tcp",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Xvfb, which WebKit needs on Linux (the xvfb package)");
    let mut line = String::new();
    if let Some(out) = child.stdout.take() {
        let _ = BufReader::new(out).read_line(&mut line);
    }
    let name = format!(":{}", line.trim());
    Some((Running(child), name))
}

#[cfg(unix)]
fn is_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

#[cfg(not(unix))]
fn is_root() -> bool {
    false
}

impl Driver {
    /// `webgl` is for pages that draw with it. In software it takes up to two seconds a frame on a busy machine, for
    /// every page, so a page without it gets the plain drawing.
    pub fn start(kind: Kind, webgl: bool) -> Self {
        let port = free_port();
        let mut display = None;
        let (mut command, wants) = match kind {
            Kind::Chromium => {
                let mut args = vec![
                    "--headless=new",
                    // A page is as wide as its window, as on a Mac.
                    "--hide-scrollbars",
                ];
                if webgl {
                    // A machine without a graphics card needs the software one.
                    args.extend([
                        "--enable-unsafe-swiftshader",
                        "--use-gl=angle",
                        "--use-angle=swiftshader",
                    ]);
                } else {
                    args.push("--disable-gpu");
                }
                if is_root() {
                    args.push("--no-sandbox");
                }
                let mut options = json!({ "args": args });
                if let Some(path) = env::var_os("CHROME") {
                    options["binary"] = json!(path.to_string_lossy());
                }
                let mut command =
                    Command::new(program("chromedriver", "CHROMEDRIVER", "CHROMEWEBDRIVER"));
                command.arg(format!("--port={port}"));
                (command, json!({ "goog:chromeOptions": options }))
            }
            Kind::Firefox => {
                let prefs = json!({ "webgl.force-enabled": true, "media.autoplay.default": 0 });
                let mut options = json!({ "args": ["-headless"], "prefs": prefs });
                if let Some(path) = env::var_os("FIREFOX") {
                    options["binary"] = json!(path.to_string_lossy());
                }
                let mut command =
                    Command::new(program("geckodriver", "GECKODRIVER", "GECKOWEBDRIVER"));
                command.args(["--port", &port.to_string()]);
                command.args(["--websocket-port", &free_port().to_string()]);
                // The page is sized from the browser's own window.
                command.arg("--allow-system-access");
                (command, json!({ "moz:firefoxOptions": options }))
            }
            Kind::Webkit if cfg!(target_os = "macos") => {
                let mut command = Command::new("safaridriver");
                command.args(["--port", &port.to_string()]);
                (command, json!({ "browserName": "safari" }))
            }
            Kind::Webkit => {
                display = screen();
                let mut command = Command::new(program(
                    "WebKitWebDriver",
                    "WEBKITDRIVER",
                    "WEBKITWEBDRIVER",
                ));
                command.arg(format!("--port={port}"));
                command.env("GDK_BACKEND", "x11");
                if is_root() {
                    command.env("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1");
                }
                let wants = match env::var_os("WEBKIT") {
                    Some(path) => {
                        let options =
                            json!({ "binary": path.to_string_lossy(), "args": ["--automation"] });
                        json!({ "webkitgtk:browserOptions": options })
                    }
                    None => json!({}),
                };
                (command, wants)
            }
        };
        if let Some((_, name)) = &display {
            command.env("DISPLAY", name);
        }
        let quiet = env::var_os("ENEDI_BROWSER_LOG").is_none();
        let out = || {
            if quiet {
                Stdio::null()
            } else {
                Stdio::inherit()
            }
        };
        let child = command
            .stdin(Stdio::null())
            .stdout(out())
            .stderr(out())
            .spawn()
            .unwrap_or_else(|e| panic!("{:?} drives {kind:?}: {e}", command.get_program()));
        let mut driver = Driver {
            kind,
            address: format!("127.0.0.1:{port}"),
            session: String::new(),
            _program: Running(child),
            _screen: display.map(|(child, _)| child),
        };
        let late = Instant::now() + Duration::from_secs(20);
        // An open port is not enough: the driver itself has to say that it takes a browser.
        while !driver
            .request_within(Duration::from_secs(2), "GET", "/status", None)
            .is_ok_and(|status| status["ready"] == true)
        {
            assert!(Instant::now() < late, "the {kind:?} driver never answered");
            std::thread::sleep(Duration::from_millis(50));
        }
        let asked = json!({ "capabilities": { "alwaysMatch": wants } });
        let session = driver
            .request("POST", "/session", Some(&asked))
            .expect("a new browser");
        driver.session = session["sessionId"]
            .as_str()
            .expect("a session")
            .to_string();
        driver.post("/timeouts", json!({ "script": 60_000, "pageLoad": 60_000 }));
        driver
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        self.request_within(Duration::from_secs(90), method, path, body)
    }

    /// `patience` is how long each part of the answer may take.
    fn request_within(
        &self,
        patience: Duration,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let mut stream = TcpStream::connect(&self.address).map_err(|e| e.to_string())?;
        let _ = stream.set_read_timeout(Some(patience));
        let body = body.map(Value::to_string).unwrap_or_default();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.address,
            body.len()
        )
        .map_err(|e| e.to_string())?;
        let mut reader = BufReader::new(stream);
        let mut length = 0;
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line).map_err(|e| e.to_string())?;
            let line = line.trim_end();
            if read == 0 || line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        let answer: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let value = answer["value"].clone();
        match value["error"].as_str() {
            Some(error) => Err(format!(
                "{error}: {}",
                value["message"].as_str().unwrap_or("")
            )),
            None => Ok(value),
        }
    }

    fn path(&self, path: &str) -> String {
        format!("/session/{}{path}", self.session)
    }

    pub fn try_post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.request("POST", &self.path(path), Some(&body))
    }

    pub fn post(&self, path: &str, body: Value) -> Value {
        self.try_post(path, body)
            .unwrap_or_else(|e| panic!("{:?} {path}: {e}", self.kind))
    }

    pub fn get(&self, path: &str) -> Value {
        self.request("GET", &self.path(path), None)
            .unwrap_or_else(|e| panic!("{:?} {path}: {e}", self.kind))
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        // The browser is a child of the driver, so it is asked to close before the driver goes.
        if !self.session.is_empty() {
            let _ = self.request("DELETE", &self.path(""), None);
        }
    }
}
