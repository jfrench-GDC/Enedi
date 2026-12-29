use enedi_platform::shop::checks::{
    ai_flags, clean_declarations, dhash, duplicate_flags, find_duplicates, fingerprint, hamming,
    parse_ai_reply, read_package, risk_of, seller_flags, verify_package_bytes, DuplicateSource,
    PackageFile, Rejected, SellerRecord,
};
use image::{ImageBuffer, Rgba};
use serde_json::json;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn prose() -> String {
    (0..60)
        .map(|i| {
            format!(
                "  - The lantern keeper of Vestry {i} hums an old song while the fog rolls over the drowned chapel steps."
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn other_prose() -> String {
    (0..60)
        .map(|i| {
            format!(
                "  - Brass engines grind beneath market {i} as couriers argue about stolen ledgers and rain."
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn png(seed: u32) -> Vec<u8> {
    let w = 64u32;
    let h = 64u32;
    let img = ImageBuffer::from_fn(w, h, |x, y| {
        let v = (x * x * seed + y * (seed + 3) + ((x * 7919 + y * 104729) % 13)) % 256;
        Rgba([v as u8, (255 - v) as u8, ((v * 3) % 256) as u8, 255])
    });
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

fn pack(files: &[(&str, Vec<u8>)], manifest: serde_json::Value) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("enedi.json", options).unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    for (name, data) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn scenario_pack(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let main = files
        .iter()
        .find(|(n, _)| n.ends_with(".yaml"))
        .map(|(n, _)| *n)
        .unwrap_or("scenario.yaml");
    pack(
        files,
        json!({"kind":"scenario","item_id":"fog-chapel","main": main, "cover":"art/cover.png"}),
    )
}

#[test]
fn declarations_must_cover_rights_ai_use_and_sources() {
    let declared = json!({
        "owns_rights": true,
        "ai_use": "none",
        "credits_sources": true,
        "accepts_terms": true
    });
    let mut bad = declared.clone();
    bad["owns_rights"] = json!(false);
    assert!(clean_declarations(&bad).is_err());
    bad = declared.clone();
    bad["ai_use"] = json!("maybe");
    assert!(clean_declarations(&bad).is_err());
    bad = declared.clone();
    bad["ai_use"] = json!("assisted");
    bad["ai_details"] = json!("");
    assert!(clean_declarations(&bad).is_err());
    bad = declared.clone();
    bad["accepts_terms"] = json!(false);
    assert!(clean_declarations(&bad).is_err());
    let mut ok = declared.clone();
    ok["ai_use"] = json!("assisted");
    ok["ai_details"] = json!("Cover sketch upscaled");
    assert_eq!(clean_declarations(&ok).unwrap().ai_use, "assisted");
}

#[test]
fn packages_need_a_matching_manifest_yaml_and_safe_file_types() {
    let item = ("scenario", "fog-chapel");
    assert!(read_package(&[1, 2, 3], item.0, item.1)
        .unwrap_err()
        .0
        .contains("readable zip"));
    let no_manifest = {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("a.yaml", options).unwrap();
        zip.write_all(b"x: 1").unwrap();
        zip.finish().unwrap().into_inner()
    };
    assert!(read_package(&no_manifest, item.0, item.1)
        .unwrap_err()
        .0
        .contains("manifest"));
    let mismatch = pack(
        &[("a.yaml", b"x: 1".to_vec())],
        json!({"kind":"ruleset","item_id":"x","main":"a.yaml"}),
    );
    assert!(read_package(&mismatch, item.0, item.1)
        .unwrap_err()
        .0
        .contains("does not match"));
    let script = scenario_pack(&[("a.yaml", b"x: 1".to_vec()), ("run.sh", b"rm".to_vec())]);
    assert!(read_package(&script, item.0, item.1)
        .unwrap_err()
        .0
        .contains(".sh are not allowed"));
    let notes = pack(
        &[("notes.txt", b"hi".to_vec())],
        json!({"kind":"scenario","item_id":"fog-chapel","main":"notes.txt"}),
    );
    assert!(read_package(&notes, item.0, item.1)
        .unwrap_err()
        .0
        .contains("no scenario YAML"));
    let ok = read_package(
        &scenario_pack(&[
            ("scenario.yaml", prose().into_bytes()),
            ("art/cover.png", png(5)),
        ]),
        item.0,
        item.1,
    )
    .unwrap();
    assert_eq!(ok.files.len(), 2);
    assert_eq!(ok.cover.unwrap().path, "art/cover.png");

    let rules_yaml = pack(
        &[("fog-rules.yaml", b"x: 1".to_vec())],
        json!({"kind":"ruleset","item_id":"fog-rules","main":"fog-rules.yaml"}),
    );
    assert!(read_package(&rules_yaml, "ruleset", "fog-rules")
        .unwrap_err()
        .0
        .contains("rule set JSON"));
    let book = r#"{"id":"fog-rules","says":"Roll a pool of fog dice and keep the highest when the lantern burns low."}"#;
    let parsed = read_package(
        &pack(
            &[("fog-rules.json", book.as_bytes().to_vec())],
            json!({"kind":"ruleset","item_id":"fog-rules","main":"fog-rules.json"}),
        ),
        "ruleset",
        "fog-rules",
    )
    .unwrap();
    assert!(fingerprint(&parsed).preview.contains("lantern burns low"));
}

#[test]
fn copied_text_files_and_images_are_caught_unrelated_work_is_not() {
    let item = ("scenario", "fog-chapel");
    let original = fingerprint(
        &read_package(
            &scenario_pack(&[
                ("scenario.yaml", prose().into_bytes()),
                ("art/cover.png", png(5)),
            ]),
            item.0,
            item.1,
        )
        .unwrap(),
    );
    let copy = fingerprint(
        &read_package(
            &scenario_pack(&[
                (
                    "renamed.yaml",
                    prose().replace("Vestry", "Vestri").into_bytes(),
                ),
                ("art/cover.png", png(5)),
            ]),
            item.0,
            item.1,
        )
        .unwrap(),
    );
    let other = fingerprint(
        &read_package(
            &scenario_pack(&[
                ("scenario.yaml", other_prose().into_bytes()),
                ("art/cover.png", png(41)),
            ]),
            item.0,
            item.1,
        )
        .unwrap(),
    );
    assert!(original.minhash.is_some());
    assert_eq!(original.images.len(), 1);

    let dupes = find_duplicates(
        &copy,
        &[DuplicateSource {
            source: "catalog".into(),
            key: "scenario:vestry".into(),
            title: "Vestry Lamp".into(),
            fingerprint: original.clone(),
        }],
    );
    assert_eq!(dupes.len(), 1);
    assert!(
        dupes[0].text_similarity >= 0.25,
        "similarity {}",
        dupes[0].text_similarity
    );
    assert_eq!(dupes[0].same_files, vec!["art/cover.png".to_string()]);
    assert_eq!(risk_of(&duplicate_flags(&dupes)), "high");

    assert!(find_duplicates(
        &other,
        &[DuplicateSource {
            source: "catalog".into(),
            key: "k".into(),
            title: "Vestry Lamp".into(),
            fingerprint: original,
        }],
    )
    .is_empty());
}

#[test]
fn image_hashes_survive_reencoding_but_separate_different_pictures() {
    let a = dhash(&PackageFile {
        path: "a.png".into(),
        data: png(5),
        ext: "png".into(),
    })
    .unwrap();
    let b = dhash(&PackageFile {
        path: "b.png".into(),
        data: png(41),
        ext: "png".into(),
    })
    .unwrap();
    assert_eq!(a.len(), 16);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(hamming(&a, &a), 0);
    assert!(hamming(&a, &b) > 6);
}

#[test]
fn new_sellers_ai_notes_and_undeclared_ai_raise_the_right_flags() {
    let now = crate_now("2026-12-10T00:00:00Z");
    let (days, flags) = seller_flags(
        &SellerRecord {
            created_at: "2026-12-08T00:00:00Z".into(),
            approved: 0,
            rejected: 1,
            reports: 0,
        },
        now,
    );
    assert_eq!(days, Some(2));
    assert_eq!(
        flags.iter().map(|f| f.code.as_str()).collect::<Vec<_>>(),
        vec!["new_account", "first_listing", "past_rejections"]
    );
    assert_eq!(risk_of(&flags), "medium");

    let ai = parse_ai_reply(&json!(
        "```json\n{\"summary\":\"x\",\"originality\":\"likely_copied\",\"known_ip\":[\"Warhammer\"],\"ai_generated\":\"high\",\"quality\":1,\"red_flags\":[\"Rules text pasted\"],\"recommendation\":\"reject\"}\n```"
    ))
    .unwrap();
    let declared = enedi_platform::shop::checks::clean_declarations(&json!({
        "owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true
    }))
    .unwrap();
    let codes: Vec<_> = ai_flags(Some(&ai), &declared)
        .into_iter()
        .map(|f| f.code)
        .collect();
    assert_eq!(
        codes,
        vec![
            "ai_copied",
            "known_ip",
            "undeclared_ai",
            "low_quality",
            "ai_red_flag"
        ]
    );
    let down = enedi_platform::shop::checks::AiNotes {
        error: Some("down".into()),
        ..Default::default()
    };
    assert_eq!(ai_flags(Some(&down), &declared)[0].code, "ai_unavailable");
    let bogus = parse_ai_reply(
        &json!([{"type":"text","text":"{\"originality\":\"bogus\",\"quality\":9}"}]),
    )
    .unwrap();
    assert_eq!(bogus.originality.as_deref(), Some("unclear"));
    assert_eq!(
        risk_of(&[enedi_platform::shop::checks::Flag {
            level: "info".into(),
            code: "x".into(),
            message: "x".into()
        }]),
        "low"
    );
}

fn crate_now(iso: &str) -> i64 {
    enedi_platform::time::parse_unix_ms(iso).unwrap()
}

#[test]
fn unknown_package_format_and_bad_dependencies_are_refused() {
    let unknown = pack(
        &[("scenario.yaml", b"id: fog\n".to_vec())],
        json!({"format": 9, "kind":"scenario","item_id":"fog-chapel","main":"scenario.yaml"}),
    );
    let err = read_package(&unknown, "scenario", "fog-chapel").unwrap_err();
    assert!(err.0.contains("newer Studio"), "{}", err.0);

    let bad_dep = pack(
        &[("scenario.yaml", b"id: fog\n".to_vec())],
        json!({
            "kind":"scenario",
            "item_id":"fog-chapel",
            "main":"scenario.yaml",
            "dependencies": [{ "kind": "spellbook", "item_id": "harbour" }]
        }),
    );
    let err = read_package(&bad_dep, "scenario", "fog-chapel").unwrap_err();
    assert!(err.0.contains("only depend on a rule set"), "{}", err.0);
}

#[test]
fn checksum_mismatch_is_rejected() {
    let err = verify_package_bytes(b"abc", 3, "00").unwrap_err();
    assert!(err.0.contains("checksum"));
    let hash = enedi_platform::shop::checks::sha256_hex(b"abc");
    verify_package_bytes(b"abc", 3, &hash).unwrap();
    let _ = Rejected::new("x");
}
