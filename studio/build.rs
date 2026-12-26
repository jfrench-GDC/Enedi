use std::env;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::PathBuf;

use flate2::read::GzDecoder;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
            manifest.join("Info.plist").display()
        );
    }
    println!("cargo:rerun-if-changed=catalog/rules.json.gz");
    println!("cargo:rerun-if-changed=catalog/catalog_runtime.json.gz");
    unpack(
        &manifest.join("catalog/rules.json.gz"),
        &out_dir.join("rules.json"),
    );
    unpack(
        &manifest.join("catalog/catalog_runtime.json.gz"),
        &out_dir.join("catalog_runtime.json"),
    );
}

fn unpack(src: &PathBuf, dest: &PathBuf) {
    let input = File::open(src).unwrap_or_else(|err| panic!("read {src:?}: {err}"));
    let mut decoder = GzDecoder::new(BufReader::new(input));
    let mut output = File::create(dest).unwrap_or_else(|err| panic!("write {dest:?}: {err}"));
    io::copy(&mut decoder, &mut output).unwrap_or_else(|err| panic!("unpack {src:?}: {err}"));
}
