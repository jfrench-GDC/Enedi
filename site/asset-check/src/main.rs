//! `check-assets` reports a missing, empty, or out-of-site file named by the homepage.
//!
//! From the repository root:
//!
//! ```text
//! cargo run --locked --manifest-path site/asset-check/Cargo.toml -- --site site
//! ```
//!
//! Exit 1 writes the same missing-file or outside-site list as
//! `python3 site/check_assets.py`. A quiet exit means every named file is
//! present and inside `site/`. Vendor staleness is `check-vendor`. Untracked
//! git paths stay on the Python asset checker. `site/build_minster.py` runs
//! this command.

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
Usage: check-assets [--site DIR]

Check that local files named by the site pages, styles, and demo exist
inside the site directory. Exit 1 when a file is missing, empty, or the
reference leaves the site.

Vendor staleness is check-vendor. Untracked git files stay on
python3 site/check_assets.py. Copying vendor files stays on
python3 site/sync_vendor.py."
                );
                return ExitCode::SUCCESS;
            }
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
    match enedi_asset_check::inspect(&site) {
        Ok(findings) => {
            if let Some(message) = findings.failure() {
                eprintln!("{message}");
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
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
        if dir.join("site").join("check_assets.py").is_file() {
            return dir.join("site");
        }
        if dir.join("check_assets.py").is_file() && dir.join("index.html").is_file() {
            return dir;
        }
        if !dir.pop() {
            eprintln!(
                "pass --site DIR (the directory that contains index.html and check_assets.py)"
            );
            std::process::exit(2);
        }
    }
}
