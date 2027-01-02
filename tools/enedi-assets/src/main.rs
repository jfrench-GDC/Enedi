//! Makes and checks Enedi's design guide, website art, app icon and packaged content.

mod content;
mod design;
mod pictures;
mod play_art;
mod poster;
#[cfg(test)]
mod scratch;
mod site;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "cargo enedi-assets <command>

  design [--check] [--out DIR]   Write system.json, tokens.css and tokens.rs, or check them. --out also makes the guide.
  site                           Check that every file the website names is in site/.
  vendor [--check]               Refresh the website's copies of covers, music and the icon, or check them.
  play-art BUNDLE                Cut the demo's art from the Enedi-Mobile design bundle.
  poster                         Cut the phone poster from the Studio film. Needs ffmpeg.
  icon SVG PNG [SIZE]            Draw the app icon on bone.
  ico SVG ICO                    Draw the app icon for Windows, in every size it shows.
  content FROM TO ALLOWLIST      Copy the games and rulebooks that ship with the app.
  listing FOLDER FILE            Write down each file of a package with its digest, to compare two builds.";

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().nth(2).unwrap_or(here).to_path_buf()
}

fn run(args: &[&str]) -> Result<String, String> {
    let root = root();
    match args {
        ["design", rest @ ..] => {
            let (mut check, mut out) = (false, None);
            let mut rest = rest.iter();
            while let Some(arg) = rest.next() {
                match *arg {
                    "--check" => check = true,
                    "--out" => out = Some(Path::new(rest.next().ok_or("--out needs a folder")?)),
                    other => return Err(format!("Unknown option {other}\n\n{USAGE}")),
                }
            }
            design::run(&root, check, out)
        }
        ["site"] => {
            for note in site::Site::new(&root).check()? {
                eprintln!("{note}");
            }
            Ok("every file the website names is in site/".into())
        }
        ["vendor", "--check"] => {
            let old = site::Site::new(&root).stale()?;
            if !old.is_empty() {
                return Err(format!(
                    "Vendored files out of date (run `cargo enedi-assets vendor`):\n  {}",
                    old.join("\n  ")
                ));
            }
            Ok("vendored files are current".into())
        }
        ["vendor"] => {
            let (wrote, kept) = site::Site::new(&root).sync()?;
            Ok(format!(
                "{wrote} vendored file(s) written, {kept} already current"
            ))
        }
        ["play-art", bundle] => {
            let made = play_art::make(Path::new(bundle), &root.join("site/assets/enedi"))?;
            let lines: Vec<String> = made
                .iter()
                .map(|(n, size)| format!("{size:>8}  play/{n}"))
                .collect();
            Ok(lines.join("\n"))
        }
        ["poster"] => Ok(format!(
            "studio-poster-mobile.jpg {}",
            poster::make(&root.join("site"))?
        )),
        ["icon", svg, png] => {
            pictures::icon(Path::new(svg), Path::new(png), 1024).map(|()| (*png).into())
        }
        ["icon", svg, png, size] => {
            let size = size.parse().map_err(|_| format!("{size} is not a size"))?;
            pictures::icon(Path::new(svg), Path::new(png), size).map(|()| (*png).into())
        }
        ["content", from, to, list] => {
            let copied = content::pack(Path::new(from), Path::new(to), Path::new(list))?;
            Ok(format!("{copied} content files"))
        }
        ["ico", svg, ico] => pictures::ico(Path::new(svg), Path::new(ico)).map(|()| (*ico).into()),
        ["listing", folder, file] => {
            let count = content::listing(Path::new(folder), Path::new(file))?;
            Ok(format!("{count} files in {file}"))
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
