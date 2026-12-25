//! Signed request contracts used by the shop and social-sync services.
//!
//! Production Neon Auth JWTs are EdDSA and verify against the JWKS. Tests use
//! HMAC-SHA256 tokens with the same `sub` / `exp` / `iss` claims, plus
//! time-limited download URLs signed the same way.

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
    verify_session(token, now, issuer, secret, None)
}

pub fn verify_session(
    token: &str,
    now: i64,
    issuer: &str,
    hmac_secret: &[u8],
    jwks: Option<&serde_json::Value>,
) -> Result<TokenClaims, String> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("Invalid session.".into());
    };
    let header_raw = b64url_decode(header).ok_or_else(|| "Invalid session.".to_string())?;
    let header_json: serde_json::Value =
        serde_json::from_slice(&header_raw).map_err(|_| "Invalid session.".to_string())?;
    let alg = header_json
        .get("alg")
        .and_then(|v| v.as_str())
        .unwrap_or("HS256");
    let signing = format!("{header}.{payload}");
    match alg {
        "HS256" => {
            if jwks.is_some() {
                return Err("Invalid session.".into());
            }
            let expected = hmac_sha256(hmac_secret, signing.as_bytes());
            let got = b64url_decode(sig).ok_or_else(|| "Invalid session.".to_string())?;
            if got.as_slice() != expected {
                return Err("Invalid session.".into());
            }
        }
        "EdDSA" => {
            let Some(jwks) = jwks else {
                return Err("Invalid session.".into());
            };
            verify_eddsa(
                jwks,
                header_json.get("kid").and_then(|v| v.as_str()),
                &signing,
                sig,
            )?;
        }
        _ => return Err("Invalid session.".into()),
    }
    claims_from_payload(payload, now, issuer)
}

fn claims_from_payload(payload: &str, now: i64, issuer: &str) -> Result<TokenClaims, String> {
    let raw = b64url_decode(payload).ok_or_else(|| "Invalid session.".to_string())?;
    let value: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| "Invalid session.".to_string())?;
    let sub = value
        .get("sub")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Invalid session.".to_string())?
        .to_string();
    let Some(exp) = value.get("exp").and_then(|v| v.as_i64()) else {
        return Err("Invalid session.".into());
    };
    if exp <= 0 || now >= exp {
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

fn verify_eddsa(
    jwks: &serde_json::Value,
    kid: Option<&str>,
    signing: &str,
    sig: &str,
) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (jwks, kid, signing, sig);
        Err("Invalid session.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use ed25519_dalek::{Signature, Verifier, VerifyingKey};
        let keys = jwks
            .get("keys")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Invalid session.".to_string())?;
        let key = keys
            .iter()
            .find(|key| {
                let alg_ok = key.get("alg").and_then(|v| v.as_str()).unwrap_or("EdDSA") == "EdDSA"
                    || key.get("crv").and_then(|v| v.as_str()) == Some("Ed25519");
                let kid_ok = kid
                    .map(|want| key.get("kid").and_then(|v| v.as_str()) == Some(want))
                    .unwrap_or(true);
                alg_ok && kid_ok
            })
            .ok_or_else(|| "Invalid session.".to_string())?;
        let x = key
            .get("x")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Invalid session.".to_string())?;
        let public = b64url_decode(x).ok_or_else(|| "Invalid session.".to_string())?;
        let public: [u8; 32] = public
            .try_into()
            .map_err(|_| "Invalid session.".to_string())?;
        let verifying =
            VerifyingKey::from_bytes(&public).map_err(|_| "Invalid session.".to_string())?;
        let sig_bytes = b64url_decode(sig).ok_or_else(|| "Invalid session.".to_string())?;
        let sig_bytes: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| "Invalid session.".to_string())?;
        verifying
            .verify(signing.as_bytes(), &Signature::from_bytes(&sig_bytes))
            .map_err(|_| "Invalid session.".to_string())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn sign_eddsa_token(
    secret: &[u8; 32],
    kid: &str,
    sub: &str,
    iss: &str,
    exp: i64,
) -> (String, serde_json::Value) {
    use ed25519_dalek::{Signer, SigningKey};
    let signing_key = SigningKey::from_bytes(secret);
    let header = b64url_encode(
        serde_json::json!({"alg":"EdDSA","typ":"JWT","kid": kid})
            .to_string()
            .as_bytes(),
    );
    let payload = b64url_encode(
        serde_json::json!({"sub": sub, "iss": iss, "exp": exp})
            .to_string()
            .as_bytes(),
    );
    let signing = format!("{header}.{payload}");
    let sig = b64url_encode(&signing_key.sign(signing.as_bytes()).to_bytes());
    let jwks = serde_json::json!({
        "keys": [{
            "alg": "EdDSA",
            "crv": "Ed25519",
            "kty": "OKP",
            "kid": kid,
            "x": b64url_encode(signing_key.verifying_key().as_bytes()),
        }]
    });
    (format!("{signing}.{sig}"), jwks)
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
    sign_object_url_for(secret, key, expires_at, "GET")
}

pub fn sign_object_url_for(secret: &[u8], key: &str, expires_at: i64, method: &str) -> String {
    let method = method.to_ascii_uppercase();
    let payload = format!("{method}:{key}:{expires_at}");
    let sig = hex_encode(&hmac_sha256(secret, payload.as_bytes()));
    format!("https://packages.test/{key}?expires={expires_at}&method={method}&sig={sig}")
}

pub fn verify_object_url(secret: &[u8], url: &str, now: i64) -> Result<String, String> {
    verify_object_url_for(secret, url, now, "GET")
}

pub fn verify_object_url_for(
    secret: &[u8],
    url: &str,
    now: i64,
    method: &str,
) -> Result<String, String> {
    let Some((_, query)) = url.split_once('?') else {
        return Err("The download link is unsigned.".into());
    };
    let mut key = String::new();
    if let Some(path) = url.split('?').next() {
        key = path.rsplit('/').next().unwrap_or("").to_string();
        if let Some(rest) = path.strip_prefix("https://packages.test/") {
            key = rest.to_string();
        } else if let Some((_, rest)) = path.split_once("/object/") {
            key = rest.to_string();
        }
    }
    let mut expires = 0i64;
    let mut sig = String::new();
    let mut signed_method = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "expires" => expires = v.parse().unwrap_or(0),
                "sig" => sig = v.to_string(),
                "method" => signed_method = v.to_ascii_uppercase(),
                _ => {}
            }
        }
    }
    if key.is_empty() || sig.is_empty() || signed_method.is_empty() {
        return Err("The download link is unsigned.".into());
    }
    if signed_method != method.to_ascii_uppercase() {
        return Err("The download link is unsigned.".into());
    }
    if now >= expires {
        return Err("The download link has expired.".into());
    }
    let payload = format!("{signed_method}:{key}:{expires}");
    let expected = hex_encode(&hmac_sha256(secret, payload.as_bytes()));
    if expected != sig {
        return Err("The download link is unsigned.".into());
    }
    Ok(key)
}
