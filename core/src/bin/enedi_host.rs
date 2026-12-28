//! Native table host process. Studio starts this for procedure and catalogue
//! tables. A catalogue table also starts the Python builtins worker.

use std::env;
use std::sync::Arc;

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use enedi_core::table_ai::TableAi;
use serde_json::json;

fn main() {
    let mut path = String::from("enedi-host.sqlite");
    let mut campaign_id = String::from("table");
    let mut bind = String::from("127.0.0.1:0");
    let mut seed = String::new();
    let mut scenario = String::new();
    let mut reset = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db" => path = args.next().unwrap_or(path),
            "--campaign" => campaign_id = args.next().unwrap_or(campaign_id),
            "--bind" => bind = args.next().unwrap_or(bind),
            "--seed" => seed = args.next().unwrap_or(seed),
            "--scenario" => scenario = args.next().unwrap_or(scenario),
            "--reset" => reset = true,
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    if reset {
        if let Ok(mut store) = enedi_core::store::Store::open(&path) {
            let _ = store.clear_session_host(&campaign_id);
        }
    }
    let campaign = seed_campaign(&seed, &scenario, &campaign_id);
    let host = NativeHost::open(&path, &campaign_id, campaign)
        .unwrap_or_else(|err| {
            eprintln!("{err}");
            std::process::exit(1);
        })
        .with_ai(TableAi::from_env());
    if !scenario.is_empty()
        && enedi_core::scenario_seed::scenario_is_catalog(std::path::Path::new(&scenario))
            .unwrap_or(true)
    {
        let catalog_seed = env::var("ENEDI_CATALOG_SEED").ok();
        host.start_catalog(&scenario, reset, catalog_seed.as_deref())
            .unwrap_or_else(|err| {
                eprintln!("{err}");
                std::process::exit(1);
            });
    }
    if !host.has_table_tokens() {
        let host_token = required_token("ENEDI_HOST_TOKEN");
        let guest_token = required_token("ENEDI_GUEST_TOKEN");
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
    let _ = std::io::Write::flush(&mut std::io::stdout());
    serve_forever(host, listener);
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
