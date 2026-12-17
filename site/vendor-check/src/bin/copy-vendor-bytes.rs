//! Copy `dice.js`, the brand icon, and vendored audio without re-encoding them.
//!
//! ```text
//! cargo run --locked --bin copy-vendor-bytes --manifest-path site/vendor-check/Cargo.toml -- --site site
//! ```
//!
//! Each destination receives the source file's bytes. WebP covers and
//! `vendor-manifest.json` stay on `python3 site/sync_vendor.py`.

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
Usage: copy-vendor-bytes --site DIR

Copy dice.js, icon.svg, and audio byte for byte into the site's vendored
folders. Prints how many files were written. Does not encode WebP covers
or rewrite vendor-manifest.json. python3 site/sync_vendor.py still does that."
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
    let Some(site) = site else {
        eprintln!("--site is required");
        return ExitCode::from(2);
    };
    match enedi_vendor_check::copy_identical(&site) {
        Ok(written) => {
            println!("{written}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}
