//! Signed request contracts used by the shop and social-sync services.
//!
//! Production Neon Auth JWTs stay on the deployed Node edge until a Rust HTTP
//! host exists. Tests use HMAC-SHA256 tokens with the same `sub` / `exp` /
//! `iss` claims, plus time-limited download URLs signed the same way.

use sha2::{Digest, Sha256};

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner);
    outer.finalize().into()
}

pub fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

pub fn b64url_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(T[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if i + 2 < bytes.len() {
            out.push(T[(b2 & 0x3f) as usize] as char);
        }
        i += 3;
    }
    out
}

pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let a = val(*bytes.get(i)?)?;
        let b = val(*bytes.get(i + 1)?)?;
        out.push((a << 2) | (b >> 4));
        if i + 2 < bytes.len() && bytes[i + 2] != b'=' {
            let c = val(bytes[i + 2])?;
            out.push((b << 4) | (c >> 2));
            if i + 3 < bytes.len() && bytes[i + 3] != b'=' {
                let d = val(bytes[i + 3])?;
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    Some(out)
}

pub fn b64_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(T[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(T[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    b64url_decode(&text.replace('+', "-").replace('/', "_"))
}

#[derive(Clone, Debug)]
pub struct TokenClaims {
    pub sub: String,
    pub exp: i64,
    pub iss: String,
}

pub fn sign_token(secret: &[u8], sub: &str, iss: &str, exp: i64) -> String {
    let header = b64url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = b64url_encode(
        serde_json::json!({"sub": sub, "iss": iss, "exp": exp})
            .to_string()
            .as_bytes(),
    );
    let signing = format!("{header}.{payload}");
    let sig = b64url_encode(&hmac_sha256(secret, signing.as_bytes()));
    format!("{signing}.{sig}")
}

pub fn verify_token(
    secret: &[u8],
    token: &str,
    now: i64,
    issuer: &str,
) -> Result<TokenClaims, String> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("Invalid session.".into());
    };
    let signing = format!("{header}.{payload}");
    let expected = hmac_sha256(secret, signing.as_bytes());
    let got = b64url_decode(sig).ok_or_else(|| "Invalid session.".to_string())?;
    if got.as_slice() != expected {
        return Err("Invalid session.".into());
    }
    let raw = b64url_decode(payload).ok_or_else(|| "Invalid session.".to_string())?;
    let value: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| "Invalid session.".to_string())?;
    let sub = value
        .get("sub")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Invalid session.".to_string())?
        .to_string();
    let exp = value.get("exp").and_then(|v| v.as_i64()).unwrap_or(0);
    if exp > 0 && now >= exp {
        return Err("Session expired.".into());
    }
    let iss = value
        .get("iss")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !issuer.is_empty() && iss != issuer {
        return Err("Invalid session.".into());
    }
    Ok(TokenClaims { sub, exp, iss })
}

pub fn bearer_token(header: &str) -> Option<&str> {
    let header = header.trim();
    let lower = header.to_ascii_lowercase();
    lower
        .starts_with("bearer ")
        .then(|| header[7..].trim())
        .filter(|t| !t.is_empty())
}

pub fn sign_object_url(secret: &[u8], key: &str, expires_at: i64) -> String {
    let payload = format!("{key}:{expires_at}");
    let sig = hex_encode(&hmac_sha256(secret, payload.as_bytes()));
    format!("https://packages.test/{key}?expires={expires_at}&sig={sig}")
}

pub fn verify_object_url(secret: &[u8], url: &str, now: i64) -> Result<String, String> {
    let Some((_, query)) = url.split_once('?') else {
        return Err("The download link is unsigned.".into());
    };
    let mut key = String::new();
    if let Some(path) = url.split('?').next() {
        key = path.rsplit('/').next().unwrap_or("").to_string();
        if let Some(rest) = path.strip_prefix("https://packages.test/") {
            key = rest.to_string();
        }
    }
    let mut expires = 0i64;
    let mut sig = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "expires" => expires = v.parse().unwrap_or(0),
                "sig" => sig = v.to_string(),
                _ => {}
            }
        }
    }
    if key.is_empty() || sig.is_empty() {
        return Err("The download link is unsigned.".into());
    }
    if now >= expires {
        return Err("The download link has expired.".into());
    }
    let payload = format!("{key}:{expires}");
    let expected = hex_encode(&hmac_sha256(secret, payload.as_bytes()));
    if expected != sig {
        return Err("The download link is unsigned.".into());
    }
    Ok(key)
}
