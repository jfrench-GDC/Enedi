//! Native table and platform host. Prints join links and never logs secrets.

use std::env;
use std::sync::{Arc, Mutex};

use enedi_core::host_http::{listen, serve, Host, HostConfig};
use enedi_core::table_host::{bind_host, join_links, lan_ips};

fn main() {
    let mut lan = false;
    let mut port = 8000u16;
    let mut public_url = String::new();
    let mut token = env::var("DM_TABLE_TOKEN").unwrap_or_else(|_| "host-token".into());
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
        ..HostConfig::default()
    })));
    if let Err(err) = serve(listener, host) {
        eprintln!("The native host stopped: {err}");
        std::process::exit(1);
    }
}
