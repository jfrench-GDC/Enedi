//! Google sign-in for a desktop app: the system browser, a loopback redirect,
//! and PKCE. The ID token Google returns is exchanged for an Enedi session.
//!
//! Needs a Google OAuth client of type "Desktop app". Its id and secret come
//! from `ENEDI_GOOGLE_CLIENT_ID` / `ENEDI_GOOGLE_CLIENT_SECRET` at build time or
//! run time, and the same client must be set on Neon Auth's Google provider.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;
use web_time::Instant;

#[cfg(not(feature = "native"))]
use crate::ureq;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const NOT_CONFIGURED: &str =
    "Google sign-in isn't set up in this build yet. Use email instead.";
/// The loopback redirect needs a local listener the browser does not have.
pub const DESKTOP_ONLY: &str = "Google sign-in runs in the desktop app. Use email here.";
const WAIT: Duration = Duration::from_secs(180);

#[cfg(not(target_arch = "wasm32"))]
fn setting(name: &str, built: Option<&'static str>) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or(built.map(str::to_string))
        .unwrap_or_default()
}

/// The browser build never carries the client secret.
#[cfg(target_arch = "wasm32")]
fn client() -> (String, String) {
    (String::new(), String::new())
}

#[cfg(not(target_arch = "wasm32"))]
fn client() -> (String, String) {
    (
        setting(
            "ENEDI_GOOGLE_CLIENT_ID",
            option_env!("ENEDI_GOOGLE_CLIENT_ID"),
        ),
        setting(
            "ENEDI_GOOGLE_CLIENT_SECRET",
            option_env!("ENEDI_GOOGLE_CLIENT_SECRET"),
        ),
    )
}

pub fn configured() -> bool {
    !crate::net::IN_BROWSER && !client().0.is_empty()
}

/// Why the Google button is off.
pub fn unavailable() -> &'static str {
    if crate::net::IN_BROWSER {
        DESKTOP_ONLY
    } else {
        NOT_CONFIGURED
    }
}

pub fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..=chunk.len() {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// PKCE verifier and its S256 challenge.
pub fn pkce() -> (String, String) {
    let mut raw = [0u8; 48];
    let _ = getrandom::fill(&mut raw);
    let verifier = base64url(&raw);
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(byte) = u8::from_str_radix(&value[i + 1..i + 3], 16) {
                    out.push(byte);
                    i += 2;
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What Google sent back to the loopback redirect: `Ok(code)` or why not.
pub fn read_redirect(request_line: &str, state: &str) -> Result<String, String> {
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or_default();
    if let Some(error) = query_value(query, "error") {
        return Err(if error == "access_denied" {
            "Google sign-in was cancelled.".into()
        } else {
            format!("Google said: {error}")
        });
    }
    if query_value(query, "state").as_deref() != Some(state) {
        return Err("Google's reply didn't match this sign-in. Try again.".into());
    }
    query_value(query, "code")
        .filter(|code| !code.is_empty())
        .ok_or_else(|| "Google returned no sign-in code.".into())
}

/// Run the browser flow and return Google's ID token.
pub fn id_token() -> Result<String, String> {
    let (client_id, client_secret) = client();
    if !configured() {
        return Err(unavailable().into());
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("Could not start Google sign-in: {err}"))?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    listener
        .set_nonblocking(true)
        .map_err(|err| err.to_string())?;
    let redirect = format!("http://127.0.0.1:{port}");
    let (verifier, challenge) = pkce();
    let state = pkce().0;
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope=openid%20email%20profile&code_challenge={challenge}&code_challenge_method=S256&state={state}&prompt=select_account",
        crate::platform::encode(&client_id),
        crate::platform::encode(&redirect),
    );
    crate::platform::open_link(&url)?;

    let deadline = Instant::now() + WAIT;
    let code = loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                if !line.starts_with("GET /") || line.starts_with("GET /favicon") {
                    let _ =
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let result = read_redirect(&line, &state);
                let page = if result.is_ok() {
                    "You're signed in. You can close this tab and return to Enedi."
                } else {
                    "Sign-in didn't finish. Return to Enedi and try again."
                };
                let body = format!(
                    "<!doctype html><meta charset=utf-8><title>Enedi</title><body style=\"font:16px system-ui;padding:48px;background:#0c0a08;color:#eee\">{page}</body>"
                );
                let _ = stream.write_all(
                    format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        .as_bytes(),
                );
                break result?;
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > deadline {
                    return Err("Google sign-in timed out. Try again.".into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(err) => return Err(format!("Google sign-in stopped: {err}")),
        }
    };

    let form = [
        ("code", code.as_str()),
        ("client_id", client_id.as_str()),
        ("client_secret", client_secret.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", verifier.as_str()),
    ];
    let reply = match crate::platform::agent()
        .post("https://oauth2.googleapis.com/token")
        .send_form(&form)
    {
        Ok(reply) | Err(ureq::Error::Status(_, reply)) => reply,
        Err(ureq::Error::Transport(_)) => {
            return Err("Can't reach Google. Check your connection.".into());
        }
    };
    let body: Value = reply
        .into_string()
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .ok_or("Google's reply was unreadable.")?;
    body.get("id_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            let why = body
                .get("error_description")
                .or_else(|| body.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("no token");
            format!("Google did not sign you in ({why}).")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_uses_url_safe_s256() {
        assert_eq!(base64url(b"hello"), "aGVsbG8");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        let (verifier, challenge) = pkce();
        assert!(verifier.len() >= 43 && !verifier.contains(['+', '/', '=']));
        assert_eq!(challenge, base64url(&Sha256::digest(verifier.as_bytes())));
    }

    #[test]
    fn the_redirect_must_carry_our_state_and_a_code() {
        assert_eq!(
            read_redirect("GET /?state=abc&code=4%2F0Ab HTTP/1.1", "abc"),
            Ok("4/0Ab".into())
        );
        assert!(read_redirect("GET /?state=evil&code=x HTTP/1.1", "abc").is_err());
        assert_eq!(
            read_redirect("GET /?error=access_denied&state=abc HTTP/1.1", "abc"),
            Err("Google sign-in was cancelled.".into())
        );
        assert!(read_redirect("GET /?state=abc HTTP/1.1", "abc").is_err());
    }
}
