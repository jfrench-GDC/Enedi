//! Native table host process. Studio starts this for written and built-in games.
//!
//! `--validate`, `--import`, `--print-state` and `--demo` answer and exit.

use std::env;
use std::sync::Arc;

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use enedi_core::table_ai::TableAi;
use enedi_core::table_cli;
use serde_json::json;

fn main() {
    let mut path = String::from("enedi-host.sqlite");
    let mut campaign_id = String::from("table");
    let mut bind = String::from("127.0.0.1:0");
    let mut seed = String::new();
    let mut scenario = String::new();
    let mut reset = false;
    let mut resume = false;
    let mut links = false;
    let mut public_url = String::new();
    let mut options = Vec::new();
    let mut mode = String::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db" => path = args.next().unwrap_or(path),
            "--campaign" => campaign_id = args.next().unwrap_or(campaign_id),
            "--bind" => bind = args.next().unwrap_or(bind),
            "--seed" => seed = args.next().unwrap_or(seed),
            "--scenario" => scenario = args.next().unwrap_or(scenario),
            "--reset" => reset = true,
            "--resume" => resume = true,
            "--print-links" => links = true,
            "--public-url" => public_url = args.next().unwrap_or(public_url),
            // Only a built-in game reads these.
            "--force" | "--non-deterministic" => options.push(arg),
            "--play-source" => {
                options.push(arg);
                options.extend(args.next());
            }
            "--validate" | "--import" | "--print-state" | "--demo" => mode = arg,
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let dice = env::var("ENEDI_CATALOG_SEED").ok();
    match mode.as_str() {
        "--validate" => return finish(table_cli::validate(&scenario)),
        "--import" => return finish(table_cli::import(&scenario)),
        "--demo" => {
            let played = table_cli::demo(&scenario, dice.as_deref(), &mut std::io::stdout());
            return finish(played.map(|()| String::new()));
        }
        _ => {}
    }
    // An old save is left as it is, so this comes before anything opens the file to write.
    if !reset && !scenario.is_empty() {
        let scenario = std::path::Path::new(&scenario);
        if let Err(why) =
            enedi_core::catalogue_play::live::refuse_old(scenario, &path, &campaign_id)
        {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
    if resume && !enedi_core::native_host::is_saved(&path, &campaign_id) {
        eprintln!("no saved table is called {campaign_id}");
        std::process::exit(1);
    }
    if let Some(folder) = std::path::Path::new(&path).parent() {
        // SQLite makes the file and not its folder.
        let _ = std::fs::create_dir_all(folder);
    }
    if reset {
        if let Ok(mut store) = enedi_core::store::Store::open(&path) {
            let _ = store.clear_session_host(&campaign_id);
        }
    }
    if env::var_os("ENEDI_HOST_OWNED").is_some() {
        end_with_owner();
    }
    let mut campaign = seed_campaign(&seed, &scenario, &campaign_id);
    // A table asked for named dice throws the same ones each time it is begun.
    let named = dice.as_deref().and_then(|dice| dice.parse::<i64>().ok());
    if let Some(named) = named.filter(|_| campaign["seed"].is_null()) {
        campaign["seed"] = json!(named);
    }
    let host = NativeHost::open(&path, &campaign_id, campaign)
        .unwrap_or_else(|err| {
            eprintln!("{err}");
            std::process::exit(1);
        })
        .with_ai(TableAi::from_env())
        .with_scenario(&scenario, !seed.is_empty())
        .with_invites(&public_url, !on_this_computer(&bind));
    host.follow_scenario().unwrap_or_else(|err| {
        eprintln!("{err}");
        std::process::exit(1);
    });
    if !scenario.is_empty()
        && enedi_core::scenario_seed::scenario_is_catalog(std::path::Path::new(&scenario))
            .unwrap_or(true)
    {
        host.start_catalog(&scenario, reset, dice.as_deref(), &options)
            .unwrap_or_else(|err| {
                eprintln!("{err}");
                std::process::exit(1);
            });
    }
    if mode == "--print-state" {
        return finish(table_cli::print_state(&host));
    }
    if !host.has_table_tokens() {
        // Studio names both. Somebody who starts a table by hand reads them from its links.
        let token = |name| match env::var(name) {
            Err(_) if links => new_token(),
            _ => required_token(name),
        };
        let host_token = token("ENEDI_HOST_TOKEN");
        let guest_token = token("ENEDI_GUEST_TOKEN");
        if host_token == guest_token {
            // Every player who opens the invite would be the GM.
            eprintln!("ENEDI_HOST_TOKEN and ENEDI_GUEST_TOKEN must differ");
            std::process::exit(1);
        }
        host.request(json!({
            "op": "tokens",
            "host_token": host_token,
            "guest_token": guest_token,
        }))
        .unwrap_or_else(|err| {
            eprintln!("{err}");
            std::process::exit(1);
        });
    }
    let host = Arc::new(host);
    let listener = serve(Arc::clone(&host), &bind).unwrap_or_else(|err| {
        eprintln!("{err}");
        std::process::exit(1);
    });
    let addr = listener.local_addr().expect("bound address");
    println!("enedi-host {addr}");
    if links {
        // A saved table keeps the tokens it had, so only the host knows them.
        let port = addr.port();
        println!("  http://127.0.0.1:{port}/gm?k={}", host.host_token());
        println!("  {}", host.invite("", port));
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
    serve_forever(host, listener);
}

/// Studio holds the other end of stdin. It closes when Studio quits, is stopped
/// or crashes, and then nobody is left to stop this table.
fn end_with_owner() {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
}

/// A token nobody can guess, for a table started without one.
fn new_token() -> String {
    let mut bytes = [0u8; 18];
    if let Err(err) = getrandom::getrandom(&mut bytes) {
        eprintln!("this computer gave no random numbers for the table's links: {err}");
        std::process::exit(1);
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn on_this_computer(bind: &str) -> bool {
    let host = bind.rsplit_once(':').map_or(bind, |(host, _)| host);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn finish(answer: Result<String, String>) {
    match answer {
        Ok(text) if text.is_empty() => {}
        Ok(text) => println!("{text}"),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}

fn seed_campaign(seed: &str, scenario: &str, campaign_id: &str) -> serde_json::Value {
    if !seed.is_empty() {
        if let Ok(text) = std::fs::read_to_string(seed) {
            if let Ok(value) = serde_json::from_str(&text) {
                return value;
            }
        }
        eprintln!("the campaign seed could not be read");
        std::process::exit(1);
    }
    if !scenario.is_empty() {
        return enedi_core::scenario_seed::campaign_from_scenario(
            std::path::Path::new(scenario),
            campaign_id,
        )
        .unwrap_or_else(|err| {
            eprintln!("{err}");
            std::process::exit(1);
        });
    }
    json!({
        "document": {"procedures": []},
        "id": campaign_id,
    })
}

fn required_token(name: &str) -> String {
    match env::var(name) {
        Ok(token) if !token.is_empty() => token,
        _ => {
            eprintln!("set {name} before starting a new table");
            std::process::exit(1);
        }
    }
}
