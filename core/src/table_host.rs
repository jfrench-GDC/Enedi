//! Join links, LAN bind, and table streaming for the native host.
//!
//! The join URL, LAN addresses, bind address, and `/api/state` revision
//! headers stay the ones `engine/dmcore/serve.py` already prints and serves.
//! `/api/stream` is the native event stream of that same revision. Secrets
//! stay out of logs.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    public_url: String,
    #[serde(default)]
    host_header: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    token: String,
    #[serde(default)]
    guest_token: String,
    #[serde(default)]
    lan: bool,
    #[serde(default)]
    lan_ips: Vec<String>,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    if_none_match: String,
}

pub fn table_host(request: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let body = match request.op.as_str() {
        "lan_ips" => json!({"ok": true, "ips": lan_ips()}),
        "bind_host" => json!({"ok": true, "host": bind_host(request.lan)}),
        "join_url" => json!({
            "ok": true,
            "join_url": join_url(
                &request.public_url,
                &request.host_header,
                port_or_default(request.port),
                &request.token,
                &request.guest_token,
                &lan_list(&request.lan_ips),
            )
        }),
        "join_bases" => json!({
            "ok": true,
            "bases": join_bases(
                &request.host_header,
                port_or_default(request.port),
                &lan_list(&request.lan_ips),
            )
        }),
        "join_links" => json!({
            "ok": true,
            "links": join_links(
                &request.public_url,
                port_or_default(request.port),
                &request.token,
                &request.guest_token,
                request.lan,
                &lan_list(&request.lan_ips),
            )
        }),
        "revision_headers" => json!({
            "ok": true,
            "headers": revision_headers(request.revision),
            "unchanged": if_none_match(&request.if_none_match, request.revision),
        }),
        "stream_event" => json!({
            "ok": true,
            "event": stream_event(request.revision),
        }),
        other => return Err(format!("unknown table host op {other}")),
    };
    serde_json::to_string(&body).map_err(|err| err.to_string())
}

pub fn bind_host(lan: bool) -> &'static str {
    if lan {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    }
}

pub fn lan_ips() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                push_lan_ip(&mut ips, addr.ip());
            }
        }
    }
    collect_interface_ips(&mut ips);
    ips.sort();
    ips.dedup();
    ips
}

fn collect_interface_ips(ips: &mut Vec<String>) {
    #[cfg(unix)]
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 {
            return;
        }
        let mut current = ifap;
        while !current.is_null() {
            let iface = &*current;
            if !iface.ifa_addr.is_null() && (*iface.ifa_addr).sa_family as i32 == libc::AF_INET {
                let addr = &*(iface.ifa_addr as *const libc::sockaddr_in);
                let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
                push_lan_ip(ips, IpAddr::V4(ip));
            }
            current = iface.ifa_next;
        }
        libc::freeifaddrs(ifap);
    }
    #[cfg(windows)]
    collect_windows_interface_ips(ips);
}

#[cfg(windows)]
fn collect_windows_interface_ips(ips: &mut Vec<String>) {
    use std::net::ToSocketAddrs;
    // Windows has no getifaddrs. Resolve the host name so LAN play still sees
    // the addresses this machine publishes, in addition to the default route.
    let host = std::env::var("COMPUTERNAME").unwrap_or_default();
    if host.is_empty() {
        return;
    }
    if let Ok(addrs) = (host.as_str(), 0).to_socket_addrs() {
        for addr in addrs {
            push_lan_ip(ips, addr.ip());
        }
    }
}

fn push_lan_ip(ips: &mut Vec<String>, ip: IpAddr) {
    if let IpAddr::V4(v4) = ip {
        if v4 != Ipv4Addr::LOCALHOST && !v4.is_unspecified() && !v4.is_loopback() {
            ips.push(v4.to_string());
        }
    }
}

fn lan_list(given: &[String]) -> Vec<String> {
    if given.is_empty() {
        lan_ips()
    } else {
        given.to_vec()
    }
}

fn port_or_default(port: u16) -> u16 {
    if port == 0 {
        8000
    } else {
        port
    }
}

pub fn join_url(
    public_url: &str,
    host_header: &str,
    port: u16,
    token: &str,
    guest_token: &str,
    lan_ips: &[String],
) -> String {
    let invite = if guest_token.is_empty() {
        token
    } else {
        guest_token
    };
    if !public_url.is_empty() {
        return format!("{}/join?k={invite}", public_url.trim_end_matches('/'));
    }
    let bases = join_bases(host_header, port, lan_ips);
    let base = bases
        .iter()
        .find(|base| !base.contains("127.0.0.1"))
        .unwrap_or(&bases[0]);
    format!("{base}/join?k={invite}")
}

pub fn join_links(
    public_url: &str,
    port: u16,
    token: &str,
    guest_token: &str,
    lan: bool,
    lan_ips: &[String],
) -> Vec<String> {
    // Nobody else reaches a host that listens only on this computer.
    let lan_ips = if lan { lan_ips } else { &[] };
    if !public_url.is_empty() || !guest_token.is_empty() {
        return vec![join_url(
            public_url,
            &format!("127.0.0.1:{port}"),
            port,
            token,
            guest_token,
            lan_ips,
        )];
    }
    if lan {
        if lan_ips.is_empty() {
            return vec![format!("http://<this-PC's-LAN-IP>:{port}/join?k={token}")];
        }
        return lan_ips
            .iter()
            .map(|ip| format!("http://{ip}:{port}/join?k={token}"))
            .collect();
    }
    vec![format!("http://127.0.0.1:{port}/join?k={token}")]
}

pub fn join_bases(host_header: &str, port: u16, lan_ips: &[String]) -> Vec<String> {
    let host = host_header.split(',').next().unwrap_or("127.0.0.1").trim();
    let mut parsed_port = port.to_string();
    if host.starts_with('[') {
        if let Some((_, rest)) = host.split_once(']') {
            if let Some(value) = rest.strip_prefix(':') {
                parsed_port = value.to_string();
            }
        }
    } else if let Some((_, value)) = host.rsplit_once(':') {
        parsed_port = value.to_string();
    }
    if parsed_port.parse::<u16>().is_err() {
        parsed_port = port.to_string();
    }
    let mut bases = vec![format!("http://127.0.0.1:{parsed_port}")];
    for ip in lan_ips {
        let url = format!("http://{ip}:{parsed_port}");
        if !bases.contains(&url) {
            bases.push(url);
        }
    }
    bases
}

pub fn revision_headers(revision: i64) -> Value {
    json!({
        "ETag": format!("\"{}\"", revision.max(0)),
        "X-State-Revision": revision.max(0).to_string(),
    })
}

pub fn if_none_match(header: &str, revision: i64) -> bool {
    let raw = header.trim();
    if raw.is_empty() || raw == "*" {
        return false;
    }
    let want = format!("\"{}\"", revision.max(0));
    raw.split(',').any(|part| {
        let token = part.trim();
        let token = token.strip_prefix("W/").unwrap_or(token).trim();
        token == want
    })
}

pub fn stream_event(revision: i64) -> String {
    format!(
        "event: state\ndata: {}\n\n",
        json!({"state_revision": revision.max(0)})
    )
}

pub fn cookie_token(cookie_header: &str) -> &str {
    for part in cookie_header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("dm_token=") {
            return value;
        }
    }
    ""
}

pub fn token_role<'a>(supplied: &str, token: &'a str, guest_token: &'a str) -> Option<&'a str> {
    if !token.is_empty() && supplied == token {
        return Some("host");
    }
    if !guest_token.is_empty() && supplied == guest_token {
        return Some("guest");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_url_prefers_a_lan_address_without_a_public_url() {
        let url = join_url(
            "",
            "127.0.0.1:8765",
            8765,
            "host-token",
            "",
            &["192.168.4.20".into()],
        );
        assert_eq!(url, "http://192.168.4.20:8765/join?k=host-token");
    }

    #[test]
    fn join_links_name_a_lan_address_only_on_an_open_host() {
        let ips = ["192.168.4.20".to_string()];
        assert_eq!(
            join_links("", 8765, "host", "guest", false, &ips),
            ["http://127.0.0.1:8765/join?k=guest"]
        );
        assert_eq!(
            join_links("", 8765, "host", "guest", true, &ips),
            ["http://192.168.4.20:8765/join?k=guest"]
        );
    }

    #[test]
    fn join_url_uses_the_public_url_and_the_guest_invite() {
        let url = join_url(
            "https://table.example",
            "127.0.0.1:8000",
            8000,
            "host-token",
            "guest-token",
            &[],
        );
        assert_eq!(url, "https://table.example/join?k=guest-token");
        assert!(!url.contains("host-token"));
    }

    #[test]
    fn lan_bind_listens_on_every_interface() {
        assert_eq!(bind_host(true), "0.0.0.0");
        assert_eq!(bind_host(false), "127.0.0.1");
    }

    #[test]
    fn lan_ips_include_interface_addresses() {
        let ips = lan_ips();
        assert!(ips.iter().all(|ip| !ip.starts_with("127.")));
        #[cfg(unix)]
        {
            let mut collected = Vec::new();
            collect_interface_ips(&mut collected);
            for ip in collected {
                assert!(ips.contains(&ip), "{ip} missing from {ips:?}");
            }
        }
    }

    #[test]
    fn join_bases_keep_the_listen_port_when_the_host_header_omits_it() {
        let bases = join_bases("table.local", 8765, &["192.168.4.20".into()]);
        assert!(
            bases.iter().any(|base| base == "http://127.0.0.1:8765"),
            "{bases:?}"
        );
        assert!(
            bases.iter().any(|base| base == "http://192.168.4.20:8765"),
            "{bases:?}"
        );
        assert!(
            !bases.iter().any(|base| base.contains(":8000")),
            "{bases:?}"
        );
    }

    #[test]
    fn a_matching_etag_leaves_the_stream_revision_unchanged() {
        assert!(if_none_match("\"4\"", 4));
        assert!(if_none_match("W/\"4\"", 4));
        assert!(!if_none_match("\"3\"", 4));
        let event = stream_event(4);
        assert!(event.contains("\"state_revision\":4"));
        assert!(!event.contains("token"));
    }
}
