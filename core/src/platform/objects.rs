//! S3-compatible object storage for shop packages and covers.
//!
//! Signed URLs keep the `expires` and `sig` query contract. When S3 is not
//! configured, the host still signs `https://packages.test/{key}` URLs.

use std::io::Read;

use sha2::{Digest, Sha256};

use super::sign::{hex_encode, hmac_sha256};

#[derive(Clone, Debug, Default)]
pub struct ObjectStore {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
}

impl ObjectStore {
    pub fn from_providers(providers: &serde_json::Value) -> Option<Self> {
        let bucket = providers
            .get("s3")
            .and_then(|s| s.get("bucket"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let access_key = providers
            .get("s3")
            .and_then(|s| s.get("access_key"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let secret_key = providers
            .get("s3")
            .and_then(|s| s.get("secret_key"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if bucket.is_empty() || access_key.is_empty() || secret_key.is_empty() {
            return None;
        }
        Some(Self {
            endpoint: providers
                .get("s3")
                .and_then(|s| s.get("endpoint"))
                .and_then(|v| v.as_str())
                .unwrap_or("https://s3.amazonaws.com")
                .trim_end_matches('/')
                .to_string(),
            bucket,
            region: providers
                .get("s3")
                .and_then(|s| s.get("region"))
                .and_then(|v| v.as_str())
                .unwrap_or("us-east-1")
                .to_string(),
            access_key,
            secret_key,
        })
    }

    fn object_url(&self, key: &str) -> String {
        format!("{}/{}/{}", self.endpoint, self.bucket, key)
    }

    pub fn put(&self, key: &str, bytes: &[u8], content_type: &str) -> Result<(), String> {
        let url = self.object_url(key);
        let headers = self.sign("PUT", key, bytes, content_type, now_amz())?;
        let mut request = ureq::put(&url).set("content-type", content_type);
        for (name, value) in headers {
            request = request.set(&name, &value);
        }
        request
            .send_bytes(bytes)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    pub fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        let url = self.object_url(key);
        let headers = self.sign("GET", key, b"", "", now_amz())?;
        let mut request = ureq::get(&url);
        for (name, value) in headers {
            request = request.set(&name, &value);
        }
        match request.call() {
            Ok(response) => {
                let mut bytes = Vec::new();
                response
                    .into_reader()
                    .read_to_end(&mut bytes)
                    .map_err(|err| err.to_string())?;
                Ok(bytes)
            }
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn presign(&self, method: &str, key: &str, expires: i64) -> String {
        let expires = expires.clamp(1, 604_800);
        let (amz_date, date) = now_amz();
        let credential = format!(
            "{}/{}/{}/s3/aws4_request",
            self.access_key, date, self.region
        );
        let host = host_of(&self.endpoint);
        let canonical_uri = format!("/{}/{}", self.bucket, key);
        let query = format!(
            "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={}&X-Amz-Date={}&X-Amz-Expires={}&X-Amz-SignedHeaders=host",
            uri_encode(&credential),
            amz_date,
            expires
        );
        let canonical =
            format!("{method}\n{canonical_uri}\n{query}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD");
        let scope = format!("{}/{}/s3/aws4_request", date, self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            hex_encode(&Sha256::digest(canonical.as_bytes()))
        );
        let signature = hex_encode(&signing_key(
            &self.secret_key,
            &date,
            &self.region,
            string_to_sign.as_bytes(),
        ));
        format!(
            "{}/{}/{}?{}&X-Amz-Signature={}",
            self.endpoint, self.bucket, key, query, signature
        )
    }

    fn sign(
        &self,
        method: &str,
        key: &str,
        body: &[u8],
        content_type: &str,
        stamp: (String, String),
    ) -> Result<Vec<(String, String)>, String> {
        let (amz_date, date) = stamp;
        let payload_hash = hex_encode(&Sha256::digest(body));
        let host = host_of(&self.endpoint);
        let canonical_uri = format!("/{}/{}", self.bucket, key);
        let mut headers =
            format!("host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
        let mut signed = "host;x-amz-content-sha256;x-amz-date".to_string();
        if !content_type.is_empty() {
            headers = format!(
                "content-type:{content_type}\nhost:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
            );
            signed = "content-type;host;x-amz-content-sha256;x-amz-date".into();
        }
        let canonical = format!("{method}\n{canonical_uri}\n\n{headers}\n{signed}\n{payload_hash}");
        let scope = format!("{}/{}/s3/aws4_request", date, self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            hex_encode(&Sha256::digest(canonical.as_bytes()))
        );
        let signature = hex_encode(&signing_key(
            &self.secret_key,
            &date,
            &self.region,
            string_to_sign.as_bytes(),
        ));
        let mut out = vec![
            ("x-amz-date".into(), amz_date),
            ("x-amz-content-sha256".into(), payload_hash),
            (
                "authorization".into(),
                format!(
                    "AWS4-HMAC-SHA256 Credential={}/{}/{}/s3/aws4_request, SignedHeaders={}, Signature={}",
                    self.access_key, date, self.region, signed, signature
                ),
            ),
        ];
        if !content_type.is_empty() {
            out.push(("content-type".into(), content_type.into()));
        }
        Ok(out)
    }
}

fn signing_key(secret: &str, date: &str, region: &str, string_to_sign: &[u8]) -> [u8; 32] {
    let k_date = hmac_sha256(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    hmac_sha256(&k_signing, string_to_sign)
}

fn host_of(endpoint: &str) -> String {
    endpoint
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(endpoint)
        .to_string()
}

fn now_amz() -> (String, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let second = tod % 60;
    (
        format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z"),
        format!("{year:04}{month:02}{day:02}"),
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as i64, d as i64)
}

fn uri_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
