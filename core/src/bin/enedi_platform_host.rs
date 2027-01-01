//! Native table and platform host. Prints join links and never logs secrets.
//!
//! `--lan` (or `--host 0.0.0.0`) lets others on the network in, `--port` and
//! `--public-url` say where, and `--token` and `--guest-token` (or `DM_TABLE_TOKEN` and
//! `DM_GUEST_TOKEN`) name the keys. `DM_TABLE_UPSTREAM` is the address of the
//! `enedi_host` whose table this host passes on. `DM_PLATFORM_LIVE=1` reads the
//! stored shop, and `DM_PLATFORM_ISSUER` names who signs accounts when no account
//! service is set.

use std::env;
use std::sync::{Arc, Mutex};

use enedi_core::host_http::{
    default_platform_state_path, listen, resolve_guest_token, resolve_signing_secret,
    resolve_table_token, serve, Host, HostConfig,
};
use enedi_core::table_host::{bind_host, join_links, lan_ips};

fn main() {
    let mut lan = false;
    let mut port = 8000u16;
    let mut public_url = String::new();
    let mut token = env::var("DM_TABLE_TOKEN").unwrap_or_default();
    let mut guest_token = env::var("DM_GUEST_TOKEN").unwrap_or_default();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lan" => lan = true,
            "--host" => {
                if args.next().as_deref() == Some("0.0.0.0") {
                    lan = true;
                }
            }
            "--port" => {
                port = args.next().and_then(|v| v.parse().ok()).unwrap_or(8000);
            }
            "--public-url" => public_url = args.next().unwrap_or_default(),
            "--token" => token = args.next().unwrap_or(token),
            "--guest-token" => guest_token = args.next().unwrap_or(guest_token),
            _ => {}
        }
    }
    token = resolve_table_token(&token, lan);
    guest_token = resolve_guest_token(&guest_token, lan);
    let signing_secret = match resolve_signing_secret(
        &env::var("DM_PLATFORM_SIGNING_SECRET").unwrap_or_default(),
        lan,
    ) {
        Ok(secret) => secret,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };
    let auth_base = env::var("NEON_AUTH_BASE_URL")
        .or_else(|_| env::var("AUTH_BASE_URL"))
        .unwrap_or_default();
    let issuer = if auth_base.is_empty() {
        env::var("DM_PLATFORM_ISSUER").unwrap_or_else(|_| "https://auth.test".into())
    } else {
        auth_base.split('/').take(3).collect::<Vec<_>>().join("/")
    };
    let jwks_url = env::var("NEON_AUTH_JWKS_URL").unwrap_or_else(|_| {
        if auth_base.is_empty() {
            String::new()
        } else {
            format!("{}/.well-known/jwks.json", auth_base.trim_end_matches('/'))
        }
    });
    let bind = bind_host(lan);
    let listener = listen(bind, port).unwrap_or_else(|err| {
        eprintln!("The native host did not bind: {err}");
        std::process::exit(1);
    });
    let port = listener
        .local_addr()
        .map(|addr| addr.port())
        .unwrap_or(port);
    println!("Players join (scan QR on GM screen, or open):");
    for link in join_links(&public_url, port, &token, &guest_token, lan, &lan_ips()) {
        println!("  {link}");
    }
    let host = Arc::new(Mutex::new(Host::new(HostConfig {
        lan,
        port,
        public_url,
        token,
        guest_token,
        signing_secret,
        issuer,
        jwks_url,
        live: env::var("DM_PLATFORM_LIVE").ok().as_deref() == Some("1") || !auth_base.is_empty(),
        database_url: env::var("DATABASE_URL").unwrap_or_default(),
        table_upstream: env::var("DM_TABLE_UPSTREAM").unwrap_or_default(),
        schedule_secret: env::var("DM_PLATFORM_SCHEDULE_SECRET").unwrap_or_default(),
        state_path: match default_platform_state_path(
            env::var("DM_PLATFORM_STATE").ok().as_deref(),
            env::var("HOME").ok().as_deref(),
            env::var("USERPROFILE").ok().as_deref(),
        ) {
            Ok(path) => path,
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        ..HostConfig::default()
    })));
    if let Err(err) = serve(listener, host) {
        eprintln!("The native host stopped: {err}");
        std::process::exit(1);
    }
}
