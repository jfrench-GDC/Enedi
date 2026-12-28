//! JWT verification for test providers.
//!
//! Production Neon Auth uses RS256 JWKS in the Node adapters. Tests mint HS256
//! tokens so expiry and signature failures can be proved without a live issuer.

use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtClaims {
    pub sub: Option<String>,
    pub exp: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtFailure {
    Expired,
    Invalid,
}

pub trait JwtVerifier {
    fn verify(&self, token: &str, now_unix: i64) -> Result<JwtClaims, JwtFailure>;
}

/// Result of a JWKS verify performed by the Node adapter (jose).
/// Rust still owns the rejection reasons.
#[derive(Debug, Clone)]
pub struct ReportedVerifier {
    pub result: Result<JwtClaims, JwtFailure>,
}

impl JwtVerifier for ReportedVerifier {
    fn verify(&self, _token: &str, _now_unix: i64) -> Result<JwtClaims, JwtFailure> {
        self.result.clone()
    }
}

impl ReportedVerifier {
    pub fn from_status(status: &str, sub: Option<String>) -> Self {
        let result = match status {
            "ok" => Ok(JwtClaims { sub, exp: None }),
            "expired" => Err(JwtFailure::Expired),
            _ => Err(JwtFailure::Invalid),
        };
        Self { result }
    }
}

/// HS256 verifier used by the in-memory test provider.
#[derive(Debug, Clone)]
pub struct Hs256Verifier {
    secret: Vec<u8>,
}

impl Hs256Verifier {
    pub fn new(secret: impl Into<Vec<u8>>) -> Self {
        Self {
            secret: secret.into(),
        }
    }

    pub fn mint(&self, sub: Option<&str>, exp: Option<i64>) -> String {
        let header = b64url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let mut payload = serde_json::Map::new();
        if let Some(sub) = sub {
            payload.insert("sub".into(), serde_json::Value::String(sub.into()));
        }
        if let Some(exp) = exp {
            payload.insert("exp".into(), serde_json::Value::Number(exp.into()));
        }
        let body = b64url_encode(serde_json::Value::Object(payload).to_string().as_bytes());
        let signing = format!("{header}.{body}");
        let sig = b64url_encode(&hmac_sha256(&self.secret, signing.as_bytes()));
        format!("{signing}.{sig}")
    }
}

impl JwtVerifier for Hs256Verifier {
    fn verify(&self, token: &str, now_unix: i64) -> Result<JwtClaims, JwtFailure> {
        let mut parts = token.split('.');
        let header_b64 = parts.next().ok_or(JwtFailure::Invalid)?;
        let payload_b64 = parts.next().ok_or(JwtFailure::Invalid)?;
        let sig_b64 = parts.next().ok_or(JwtFailure::Invalid)?;
        if parts.next().is_some() {
            return Err(JwtFailure::Invalid);
        }
        let header_bytes = b64url_decode(header_b64).ok_or(JwtFailure::Invalid)?;
        let header: Header =
            serde_json::from_slice(&header_bytes).map_err(|_| JwtFailure::Invalid)?;
        if header.alg != "HS256" {
            return Err(JwtFailure::Invalid);
        }
        let signing = format!("{header_b64}.{payload_b64}");
        let expected = hmac_sha256(&self.secret, signing.as_bytes());
        let given = b64url_decode(sig_b64).ok_or(JwtFailure::Invalid)?;
        if !constant_eq(&expected, &given) {
            return Err(JwtFailure::Invalid);
        }
        let payload_bytes = b64url_decode(payload_b64).ok_or(JwtFailure::Invalid)?;
        let payload: Payload =
            serde_json::from_slice(&payload_bytes).map_err(|_| JwtFailure::Invalid)?;
        if let Some(exp) = payload.exp {
            if now_unix >= exp {
                return Err(JwtFailure::Expired);
            }
        }
        Ok(JwtClaims {
            sub: payload.sub.filter(|s| !s.is_empty()),
            exp: payload.exp,
        })
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
}

#[derive(Deserialize)]
struct Payload {
    sub: Option<String>,
    exp: Option<i64>,
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let hashed = Sha256::digest(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(B64[((n >> 6) & 63) as usize] as char);
        out.push(B64[(n & 63) as usize] as char);
        i += 3;
    }
    match bytes.len() - i {
        1 => {
            let n = (bytes[i] as u32) << 16;
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
        }
        2 => {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            out.push(B64[((n >> 6) & 63) as usize] as char);
        }
        _ => {}
    }
    out
}

pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let remain = bytes.len() - i;
        let a = val(*bytes.get(i)?)?;
        let b = val(*bytes.get(i + 1)?)?;
        out.push((a << 2) | (b >> 4));
        if remain == 2 {
            break;
        }
        let c = val(*bytes.get(i + 2)?)?;
        out.push((b << 4) | (c >> 2));
        if remain == 3 {
            break;
        }
        let d = val(*bytes.get(i + 3)?)?;
        out.push((c << 6) | d);
        i += 4;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc_vector() {
        // HMAC-SHA256 key="key", data="The quick brown fox jumps over the lazy dog"
        let mac = hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn expired_token_is_rejected() {
        let v = Hs256Verifier::new(b"secret");
        let token = v.mint(Some("user-1"), Some(10));
        assert_eq!(v.verify(&token, 10), Err(JwtFailure::Expired));
        assert_eq!(v.verify(&token, 11), Err(JwtFailure::Expired));
        assert_eq!(v.verify(&token, 9).unwrap().sub.as_deref(), Some("user-1"));
    }
}
