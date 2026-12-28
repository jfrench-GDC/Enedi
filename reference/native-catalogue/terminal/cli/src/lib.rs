//! Native CLI host for procedure campaigns and catalog play.

pub mod args;
pub mod catalog;
pub mod content;
pub mod host;
pub mod play;

use std::io::{self, BufRead, Write};
use std::process;

use args::{parse, parse_env, Args};
use content::{catalog_or_builtin, parse_document, read_path, rust_import, validate_text};
use play::{demo, interactive, Table};
use serde_json::Value;

pub fn run_from_env() -> i32 {
    match parse_env() {
        Ok(args) => run(
            &args,
            &mut io::stdin().lock(),
            &mut io::stdout(),
            &mut io::stderr(),
        ),
        Err(err) => {
            let _ = writeln!(io::stderr(), "{}", err.message);
            err.code
        }
    }
}

pub fn run_args(argv: &[&str]) -> i32 {
    match parse(argv.iter().copied()) {
        Ok(args) => run(
            &args,
            &mut io::stdin().lock(),
            &mut io::stdout(),
            &mut io::stderr(),
        ),
        Err(err) => {
            let _ = writeln!(io::stderr(), "{}", err.message);
            err.code
        }
    }
}

pub fn run(
    args: &Args,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    error: &mut dyn Write,
) -> i32 {
    match run_inner(args, input, output, error) {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(error, "{message}");
            1
        }
    }
}

fn run_inner(
    args: &Args,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    error: &mut dyn Write,
) -> Result<i32, String> {
    let text = read_path(&args.scenario)?;

    if args.rust_import {
        match rust_import(&text) {
            Ok(report) => {
                let id = report.get("id").and_then(Value::as_str).unwrap_or("");
                writeln!(output, "Rust import kept {id:?}.").map_err(|err| err.to_string())?;
                return Ok(0);
            }
            Err(diagnostics) => {
                writeln!(
                    output,
                    "Rust import refused {:?}. Nothing was imported.",
                    args.scenario.display().to_string()
                )
                .map_err(|err| err.to_string())?;
                for diagnostic in &diagnostics {
                    writeln!(output, "  - {}: {}", diagnostic.path, diagnostic.message)
                        .map_err(|err| err.to_string())?;
                }
                return Ok(1);
            }
        }
    }

    if let Ok(value) = parse_document(&text) {
        if catalog_or_builtin(&value) {
            return catalog::run(args, input, output, error);
        }
    }

    let loaded = match validate_text(&text) {
        Ok(loaded) => loaded,
        Err(diagnostics) => {
            if args.validate {
                writeln!(
                    output,
                    "Scenario {:?}: {} issue(s)",
                    args.scenario.display().to_string(),
                    diagnostics.len()
                )
                .map_err(|err| err.to_string())?;
                for diagnostic in &diagnostics {
                    writeln!(output, "  - {}: {}", diagnostic.path, diagnostic.message)
                        .map_err(|err| err.to_string())?;
                }
                return Ok(1);
            }
            if diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "COMPATIBILITY")
            {
                return Err(diagnostics[0].message.clone());
            }
            if !args.force {
                writeln!(
                    error,
                    "Scenario {:?} has {} issue(s):",
                    args.scenario.display().to_string(),
                    diagnostics.len()
                )
                .map_err(|err| err.to_string())?;
                for diagnostic in &diagnostics {
                    writeln!(error, "  - {}: {}", diagnostic.path, diagnostic.message)
                        .map_err(|err| err.to_string())?;
                }
                writeln!(error, "Fix them, or pass --force to run anyway.")
                    .map_err(|err| err.to_string())?;
                return Ok(1);
            }
            writeln!(
                error,
                "[warning] running with {} unresolved issue(s)",
                diagnostics.len()
            )
            .map_err(|err| err.to_string())?;
            return Err(
                "the authoring document did not compile, so no campaign was started".into(),
            );
        }
    };

    if args.validate {
        writeln!(
            output,
            "Scenario {:?} is play-ready. {} procedure(s).",
            loaded.id,
            loaded
                .plan
                .get("procedures")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0)
        )
        .map_err(|err| err.to_string())?;
        return Ok(0);
    }

    if matches!(
        args.provider.as_deref(),
        Some("ollama" | "openai" | "auto" | "scripted")
    ) {
        return Err(
            "A human-led --manual game does not need a model. AI providers are not available in this CLI."
                .into(),
        );
    }
    if !args.manual && !args.demo && !args.print_state {
        return Err(
            "A human-led --manual game does not need a model. AI providers are not available in this CLI."
                .into(),
        );
    }

    let seed = args.seed.unwrap_or(1);
    let mut table = if let Some(resume) = args.resume.as_deref() {
        Table::resume(&args.db, resume, args.seed)?
    } else {
        let campaign_id = args
            .campaign
            .clone()
            .unwrap_or_else(|| format!("campaign-{}", process::id()));
        Table::start(&args.db, &campaign_id, &loaded, seed)?
    };

    if args.resume.is_some() {
        writeln!(output, "Resumed campaign {}.", table.campaign_id())
            .map_err(|err| err.to_string())?;
    } else {
        writeln!(
            output,
            "Started campaign {} from scenario {:?}.",
            table.campaign_id(),
            loaded.id
        )
        .map_err(|err| err.to_string())?;
    }

    if args.print_state {
        writeln!(
            output,
            "{}",
            serde_json::to_string_pretty(&table.campaign).map_err(|err| err.to_string())?
        )
        .map_err(|err| err.to_string())?;
        return Ok(0);
    }

    if args.demo {
        demo(&mut table, output)?;
        return Ok(0);
    }

    if args.manual {
        interactive(&mut table, input, output)?;
        return Ok(0);
    }

    Err(
        "A human-led --manual game does not need a model. AI providers are not available in this CLI."
            .into(),
    )
}
