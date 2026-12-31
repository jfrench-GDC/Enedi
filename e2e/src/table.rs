//! A native table host for one test, and a folder that goes when the test ends.

use crate::driver::Running;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// The repository.
pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().unwrap_or(here).to_path_buf()
}

fn named(variable: &str, built: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| root().join(built), PathBuf::from)
}

/// Studio's browser build, from `bash studio/web/build.sh`.
pub fn built_studio() -> PathBuf {
    let web = named("DM_STUDIO_WEB", "studio/target/web");
    assert!(
        web.join("app.js").is_file(),
        "no browser build of Studio in {}. Run bash studio/web/build.sh",
        web.display()
    );
    web
}

pub struct Scratch(PathBuf);

/// A new folder that goes when the test ends.
pub fn scratch() -> Scratch {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "enedi-browser-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let path = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&path).expect("a folder for the test");
    Scratch(path)
}

impl Scratch {
    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn write(&self, name: &str, body: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(&path, body).expect("a file for the test");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Table {
    running: Option<Running>,
    pub address: String,
}

impl Table {
    /// Starts a host with these arguments and settings, on a free port. The host token is `host-token` and the
    /// guest token is `guest-token`.
    pub fn start(args: &[&str], settings: &[(&str, &str)]) -> Self {
        let program = named("ENEDI_HOST", "core/target/debug/enedi_host");
        let mut child = Command::new(&program)
            .args(args)
            .args(["--bind", "127.0.0.1:0"])
            .current_dir(root())
            .env("ENEDI_HOST_TOKEN", "host-token")
            .env("ENEDI_GUEST_TOKEN", "guest-token")
            .env("DM_STUDIO_WEB", built_studio())
            .envs(settings.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("{}: {e}. Build it with cargo in core", program.display()));
        let address = address(&mut child);
        Table {
            running: Some(Running(child)),
            address,
        }
    }

    /// Asks the host to stop, as closing the app does, and waits until it has.
    pub fn stop(&mut self) {
        if let Some(mut running) = self.running.take() {
            if cfg!(unix) {
                let _ = Command::new("kill")
                    .arg(running.0.id().to_string())
                    .status();
                let _ = running.0.wait();
            }
        }
    }
}

fn address(child: &mut Child) -> String {
    let (tell, told) = mpsc::channel();
    let out = child.stdout.take().expect("the host's words");
    let mut trouble = child.stderr.take().expect("the host's trouble");
    std::thread::spawn(move || {
        // Read to the end, so a host that keeps talking never waits for a reader.
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(address) = line.strip_prefix("enedi-host ") {
                let _ = tell.send(address.trim().replace("0.0.0.0", "127.0.0.1"));
            }
        }
    });
    let (cry, cried) = mpsc::channel();
    std::thread::spawn(move || {
        let mut said = Vec::new();
        let mut chunk = [0; 1024];
        while let Ok(read @ 1..) = trouble.read(&mut chunk) {
            said.extend_from_slice(&chunk[..read]);
        }
        let _ = cry.send(String::from_utf8_lossy(&said).into_owned());
    });
    told.recv_timeout(Duration::from_secs(20))
        .unwrap_or_else(|_| {
            let _ = child.kill();
            let said = cried
                .recv_timeout(Duration::from_secs(2))
                .unwrap_or_default();
            panic!("the host did not start: {said}")
        })
}
