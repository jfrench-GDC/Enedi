//! Package reading, fingerprints, declarations, and review flags, with types.
//!
//! The rules are `enedi_core::platform::checks`, which the Rust shop host uses
//! too, so a package gets the same answer from either.

use enedi_core::platform::checks as core;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use enedi_core::platform::checks::{
    dhash, hamming, minhash, prose_of, read_package, similarity, words, Package, PackageFile,
    Rejected, AI_PROMPT, MAX_PACKAGE_BYTES,
};
pub use enedi_core::platform::sha256_hex;

/// Core answers in the shapes these types name.
fn typed<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("the shop rules answer in their own shape")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declarations {
    pub owns_rights: bool,
    pub ai_use: String,
    pub ai_details: String,
    pub sources: String,
    pub credits_sources: bool,
    pub accepts_terms: bool,
}

pub fn clean_declarations(d: &Value) -> Result<Declarations, Rejected> {
    core::clean_declarations(d).map(typed)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credits {
    pub designer: String,
    pub author: String,
    pub publisher: String,
    pub developer: String,
}

pub fn clean_price(body: &Value) -> Result<(i64, &'static str), Rejected> {
    core::clean_price(body)
}

pub fn clean_credits(c: &Value) -> Credits {
    typed(core::clean_credits(c))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FilePrint {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImagePrint {
    pub path: String,
    pub dhash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fingerprint {
    pub files: Vec<FilePrint>,
    pub images: Vec<ImagePrint>,
    pub minhash: Option<Vec<u32>>,
    pub words: usize,
    pub preview: String,
}

pub fn fingerprint(pkg: &Package) -> Fingerprint {
    typed(core::fingerprint(pkg))
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateSource {
    pub source: String,
    pub key: String,
    pub title: String,
    pub fingerprint: Fingerprint,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DuplicateHit {
    pub source: String,
    pub key: String,
    pub title: String,
    pub same_files: Vec<String>,
    pub similar_images: Vec<String>,
    pub text_similarity: f64,
}

pub fn find_duplicates(fp: &Fingerprint, others: &[DuplicateSource]) -> Vec<DuplicateHit> {
    let others: Vec<Value> = others.iter().map(|other| json!(other)).collect();
    typed(json!(core::find_duplicates(&json!(fp), &others)))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Flag {
    pub level: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SellerRecord {
    pub created_at: String,
    pub approved: i64,
    pub rejected: i64,
    pub reports: i64,
}

/// The account's age in days, when it is known, and what a reviewer should note.
pub fn seller_flags(seller: &SellerRecord, now_ms: i64) -> (Option<i64>, Vec<Flag>) {
    let mut found = core::seller_flags(&json!(seller), now_ms);
    (found["days"].as_i64(), typed(found["flags"].take()))
}

pub fn duplicate_flags(dupes: &[DuplicateHit]) -> Vec<Flag> {
    let dupes: Vec<Value> = dupes.iter().map(|hit| json!(hit)).collect();
    typed(json!(core::duplicate_flags(&dupes)))
}

pub fn compile_flag(pkg: &Package) -> Option<Flag> {
    core::compile_flag(pkg).map(typed)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiNotes {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub originality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_ip: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_generated: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub red_flags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
}

pub fn ai_flags(ai: Option<&AiNotes>, declarations: &Declarations) -> Vec<Flag> {
    let flags = core::ai_flags(&json!(ai), &json!(declarations));
    typed(json!(flags))
}

pub fn risk_of(flags: &[Flag]) -> &'static str {
    let flags: Vec<Value> = flags.iter().map(|flag| json!(flag)).collect();
    core::risk_of(&flags)
}

pub fn parse_ai_reply(content: &Value) -> Result<AiNotes, Rejected> {
    core::parse_ai_reply(content)
        .map(typed)
        .map_err(Rejected::new)
}

pub fn verify_package_bytes(
    bytes: &[u8],
    expected_len: u64,
    expected_sha256: &str,
) -> Result<(), Rejected> {
    if bytes.len() as u64 != expected_len || sha256_hex(bytes) != expected_sha256 {
        return Err(Rejected::new(
            "The uploaded package does not match its checksum. Try submitting again.",
        ));
    }
    Ok(())
}
