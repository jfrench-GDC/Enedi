//! `check-vendor` reports a vendored site file that is missing or stale.
//!
//! From the repository root:
//!
//! ```text
//! cargo run --locked --manifest-path site/vendor-check/Cargo.toml -- --site site
//! ```
//!
//! Exit 1 prints the same list as `python3 site/sync_vendor.py --check`.
//! A current tree prints `vendored files are current`. This command does not
//! copy files, encode covers, or rewrite `vendor-manifest.json`.
//! `site/sync_vendor.py` still does that copy. `site/build_minster.py` runs
//! this check before it writes.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let mut site: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "\
Usage: check-vendor [--check] [--site DIR]

Report vendored files that are missing, whose source sha256 no longer matches
vendor-manifest.json, or whose byte-for-byte copy differs. Exit 1 and print
the same list as python3 site/sync_vendor.py --check.

This command does not copy files, encode WebP, or rewrite the manifest.
python3 site/sync_vendor.py still refreshes those copies.
site/build_minster.py runs this check before it writes."
                );
                return ExitCode::SUCCESS;
            }
            "--check" => {}
            "--site" => {
                let Some(value) = args.next() else {
                    eprintln!("--site needs a directory");
                    return ExitCode::from(2);
                };
                site = Some(PathBuf::from(value));
            }
            other => {
                eprintln!("unknown argument {other}");
                return ExitCode::from(2);
            }
        }
    }
    let site = site.unwrap_or_else(default_site);
    match enedi_vendor_check::stale(&site) {
        Ok(lines) => {
            if lines.is_empty() {
                println!("vendored files are current");
                ExitCode::SUCCESS
            } else {
                println!(
                    "Vendored files out of date (run python3 site/sync_vendor.py):\n  {}",
                    lines.join("\n  ")
                );
                ExitCode::from(1)
            }
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn default_site() -> PathBuf {
    let mut dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if dir.join("site").join("sync_vendor.py").is_file() {
            return dir.join("site");
        }
        if dir.join("sync_vendor.py").is_file() && dir.join("index.html").is_file() {
            return dir;
        }
        if !dir.pop() {
            eprintln!(
                "pass --site DIR (the directory that contains index.html and sync_vendor.py)"
            );
            std::process::exit(2);
        }
    }
}
