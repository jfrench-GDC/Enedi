//! Lay out the Windows app: one folder that holds everything Enedi needs.
//!
//!   package_windows <studio.exe> <enedi_host.exe> <browser build> <new folder>
//!
//! Studio and the table host look beside themselves for `engine` and `studio-web`.

use std::path::{Path, PathBuf};

#[path = "../tests/support/content.rs"]
mod content;

/// Parts of the Visual C++ runtime, which a new Windows machine does not have.
const RUNTIME: &[&str] = &["VCRUNTIME140", "MSVCP140"];

/// Copy a program under its installed name, and refuse one that needs more than Windows.
fn program(from: &Path, to: &Path) {
    let bytes = std::fs::read(from).unwrap_or_else(|err| panic!("{}: {err}", from.display()));
    for library in RUNTIME {
        let name = library.as_bytes();
        assert!(
            !bytes.windows(name.len()).any(|at| at == name),
            "{} needs {library}. Build it with -C target-feature=+crt-static",
            from.display()
        );
    }
    std::fs::copy(from, to).unwrap();
}

/// Which build this is, as packaging/macos/build-app.sh writes it for the Mac.
fn build() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let studio = std::fs::read_to_string(root.join("studio/Cargo.toml")).unwrap();
    let version = studio
        .lines()
        .find_map(|line| line.strip_prefix("version = "))
        .expect("Studio's version");
    format!(
        "{{\"version\": {version}, \"build\": {}, \"commit\": \"{}\"}}\n",
        git(&["rev-list", "--count", "HEAD"]),
        git(&["rev-parse", "HEAD"])
    )
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [studio, host, web, app] = args.as_slice() else {
        eprintln!("usage: package_windows <studio.exe> <enedi_host.exe> <browser build> <folder>");
        std::process::exit(2);
    };
    assert!(!app.exists(), "{} is already there", app.display());
    assert!(
        web.join("index.html").is_file() && web.join("app_bg.wasm").is_file(),
        "{} is not a browser build",
        web.display()
    );
    std::fs::create_dir_all(app).unwrap();
    program(studio, &app.join("Enedi.exe"));
    program(host, &app.join("enedi_host.exe"));
    let pages = content::copy(web, &app.join("studio-web"), &|_| true);
    let games = content::shipped(&app.join("engine"));
    std::fs::write(app.join("engine/build.json"), build()).unwrap();
    println!(
        "{}: 2 programs, {pages} browser files and {games} content files",
        app.display()
    );
}
