//! Sample accounts and store data for `--snap` scenes of the admin and store pages.

use serde_json::json;

use crate::model::{Credits, Studio, Surface};
use crate::platform::Session;
use crate::store::{Checks, Duplicate, Event, Flag, Listing, Report, Submission};
use crate::users::{Stats, UserRow};

fn sign_in(s: &mut Studio, admin: bool) {
    s.platform.session = Some(Session {
        cookie: String::new(),
        user_id: "demo-admin".into(),
        email: "admin@enedi.app".into(),
        name: "Justin".into(),
        role: if admin { "admin".into() } else { "user".into() },
        banned: false,
        email_verified: true,
    });
    s.platform.admin = admin;
    s.welcome = None;
}

fn submission(id: &str, title: &str, status: &str, risk: &str, owner: &str) -> Submission {
    Submission {
        id: id.into(),
        owner_id: format!("{owner}-id"),
        owner_name: owner.into(),
        kind: "scenario".into(),
        item_id: title.to_lowercase().replace(' ', "-"),
        title: title.into(),
        summary: "A lamplighter owes a debt to the river spirits, and the town must decide whether to pay it.".into(),
        credits: Credits { designer: owner.into(), author: owner.into(), ..Credits::default() },
        declarations: json!({ "owns_rights": true, "ai_use": "assisted", "ai_details": "Cover painted over an AI sketch.", "sources": "Font: IM FELL English (OFL)." }),
        version: 1,
        status: status.into(),
        risk: risk.into(),
        package_bytes: 351_177,
        files: json!([{ "path": "lamplighter.yaml", "bytes": 4120 }, { "path": "lamplighter.art/cover.png", "bytes": 340_000 }]),
        submitted_at: Some("2026-12-10T10:00:00+00:00".into()),
        created_at: "2026-12-10T10:00:00+00:00".into(),
        ..Submission::default()
    }
}

fn store(s: &mut Studio) {
    let listing = Listing {
        id: "demo-l1".into(),
        kind: "scenario".into(),
        item_id: "lamplighter".into(),
        title: "The Lamplighter's Debt".into(),
        summary: "A lamplighter owes a debt to the river spirits, and the town must decide whether to pay it.".into(),
        credits: Credits { designer: "Mira Holt".into(), author: "Mira Holt".into(), ..Credits::default() },
        version: 2,
        price_minor: 450,
        price_currency: "USD".into(),
        owner_name: "Mira Holt".into(),
        package_bytes: 351_177,
        listing_key: "demo".into(),
        ..Listing::default()
    };
    s.seed_store(
        vec![listing],
        Vec::new(),
        vec![
            submission(
                "demo-a",
                "Ember Hollow Redux",
                "pending",
                "high",
                "quickseller",
            ),
            submission(
                "demo-b",
                "The Lamplighter's Debt",
                "pending",
                "low",
                "Mira Holt",
            ),
            submission(
                "demo-c",
                "Salt and Iron",
                "changes_requested",
                "medium",
                "Ade",
            ),
        ],
        vec![Report {
            id: "demo-r1".into(),
            submission_id: "demo-l1".into(),
            reason: "ai_slop".into(),
            details: "Most of the text reads as unedited AI output.".into(),
            status: "open".into(),
            created_at: "2026-12-10T11:00:00+00:00".into(),
            ..Report::default()
        }],
    );
}

pub fn login(s: &mut Studio) {
    s.platform.session = None;
    s.platform.gate = true;
}

pub fn users(s: &mut Studio) {
    sign_in(s, true);
    store(s);
    let row =
        |id: &str, name: &str, email: &str, role: &str, banned: bool, verified: bool| UserRow {
            id: id.into(),
            name: name.into(),
            email: email.into(),
            email_verified: verified,
            role: role.into(),
            banned,
            ban_reason: banned.then(|| "Uploaded a copied module.".into()),
            created_at: "2026-12-01T09:00:00+00:00".into(),
            last_active: Some("2026-12-10T09:30:00+00:00".into()),
            sessions: if banned { 0 } else { 2 },
            submissions: 1,
            total: 4,
            ..UserRow::default()
        };
    s.seed_users(
        Stats {
            users: 4,
            verified: 3,
            admins: 1,
            banned: 1,
            new_this_week: 2,
            active_today: 3,
            pending_reviews: 2,
            open_reports: 1,
        },
        vec![
            row("u1", "Justin", "admin@enedi.app", "admin", false, true),
            row("u2", "Mira Holt", "mira@example.com", "user", false, true),
            row("u3", "quickseller", "quick@example.com", "user", true, true),
            row("u4", "Ade", "ade@example.com", "user", false, false),
        ],
    );
    s.platform.users.selected = Some("u3".into());
    s.enter_surface(Surface::Users);
}

pub fn review(s: &mut Studio) {
    sign_in(s, true);
    store(s);
    s.enter_surface(Surface::Review);
    let store = &mut s.platform.store;
    store.review_pick = Some("demo-a".into());
    store.checks = Some(Checks {
        submission_id: "demo-a".into(),
        flags: vec![
            Flag {
                level: "high".into(),
                code: "copied_text".into(),
                message: "Text closely matches the built-in catalog (Ember Hollow) (92%).".into(),
            },
            Flag {
                level: "high".into(),
                code: "same_images".into(),
                message: "3 image(s) look like the built-in catalog (Ember Hollow).".into(),
            },
            Flag {
                level: "info".into(),
                code: "ai_unavailable".into(),
                message: "AI review notes unavailable; review by hand.".into(),
            },
            Flag {
                level: "medium".into(),
                code: "new_account".into(),
                message: "Account is 1 day old.".into(),
            },
        ],
        duplicates: vec![Duplicate {
            source: "catalog".into(),
            key: "scenario:ember-hollow".into(),
            title: "Ember Hollow".into(),
            same_files: Vec::new(),
            similar_images: vec!["cover.png".into(), "mill.png".into(), "chapel.png".into()],
            text_similarity: 0.92,
        }],
        ai: json!({ "error": "AI Gateway is not enabled on this plan." }),
        seller: json!({ "days": 1, "approved": 0, "rejected": 0, "reports": 0, "email_verified": true }),
        fingerprint: json!({ "preview": "The mill wheel has not turned since the fever came. Smoke hangs over Ember Hollow..." }),
        ran_at: "2026-12-10T10:01:00+00:00".into(),
    });
    store.events = vec![Event {
        id: 1,
        action: "submitted".into(),
        at: "2026-12-10T10:00:00+00:00".into(),
        ..Event::default()
    }];
}

fn kit_card(s: &mut Studio, book: &str, kind: &str, id: &str) {
    sign_in(s, false);
    s.open_rules_book(book);
    s.open_kit_kind(kind);
    s.select_kit_entry(kind, id);
    s.draft_mut("@kit.face").text = "open".into();
}

pub fn cards(s: &mut Studio) {
    kit_card(s, "dicebound", "enemies", "sealed-abomata");
}

pub fn cards_edit(s: &mut Studio) {
    sign_in(s, false);
    s.duplicate_ruleset("dicebound");
    s.open_kit_kind("enemies");
    s.select_kit_entry("enemies", "sealed-abomata");
    s.draft_mut("@kit.face").text = "open".into();
    s.select_card_slot("attacks");
}

pub fn cards_item(s: &mut Studio) {
    kit_card(s, "dicebound", "items", "knife");
}

pub fn cards_art(s: &mut Studio) {
    kit_card(s, "ember-lite", "enemies", "skaab-goliath");
}

fn fight_state() -> serde_json::Value {
    let abomata = json!({
        "id": "enemy-abomata", "template": "sealed-abomata", "name": "The Sealed Abomata",
        "hp": 15, "max_hp": 22, "ac": 14, "to_hit": 2, "damage": "1d8", "tier": "boss",
        "resist": {"cut": 2, "smash": 2}, "vuln": {"pierce": 1},
        "attack_table": [
            {"band": "2-12", "name": "Crushing Bulk", "damage": "1d6"},
            {"band": "13-22", "name": "Bell-Tongue Lash", "damage": "1d8"},
            {"band": "23-32", "name": "Seal-Scream", "damage": "1d10"},
            {"band": "33-40", "name": "Red Tide", "damage": "2d6"}
        ],
        "weak_points": [{"id": "cracked-seal", "name": "cracked seal"}]
    });
    let townsman = json!({
        "id": "enemy-red-townsman", "template": "red-townsman", "name": "Red Townsman",
        "hp": 2, "max_hp": 3, "ac": 10, "to_hit": 1, "damage": "1d4", "tier": "minion",
        "resist": {}, "vuln": {}
    });
    json!({
        "scenario": "Nightmare at Minster-on-Sea",
        "system": {"id": "dicebound", "family": "dicebound", "sheet": "dicebound", "journal": ["scenario", "locations", "evidence", "enemies", "gear", "help"]},
        "location": {"name": "The Town Square", "description": "The bell hangs silent over the square.", "exits": []},
        "pc": {"name": "Charles", "hp": 9, "max_hp": 12},
        "scene": {"threat": true},
        "enemies": [abomata, townsman],
        "journal_codex": {
            "enemies": [
                {"id": "enemy:sealed-abomata", "section": "enemy", "title": "The Sealed Abomata", "name": "The Sealed Abomata",
                 "tier": "boss", "status": "new", "text": "A sealed plate of wet iron and meat.",
                 "damage": "1d8", "expansions": [{"text": "Attack: 1d8"}]},
                {"id": "enemy:red-townsman", "section": "enemy", "title": "Red Townsman", "name": "Red Townsman",
                 "tier": "minion", "status": "reviewed", "text": "Corrupt townsfolk in red hoods.", "hp": 3}
            ]
        },
        "transcript": [
            {"role": "gm", "text": "The bell-cage splits. Something sealed in iron drags itself into the square."},
            {"role": "gm", "text": "A townsman in a red hood steps between you and the chapel."}
        ]
    })
}

pub fn fight(s: &mut Studio) {
    sign_in(s, false);
    s.enter_surface(Surface::Desk);
    s.desk_face = crate::model::DeskFace::Player;
    let dumped = std::env::var("DM_DEMO_STATE")
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok());
    s.table_state = Some(dumped.unwrap_or_else(fight_state));
}

/// A new Call of Cthulhu run, before the first scene: "who are you".
pub fn chargen(s: &mut Studio) {
    sign_in(s, false);
    s.enter_surface(Surface::Desk);
    s.desk_face = crate::model::DeskFace::Player;
    let dumped = std::env::var("DM_DEMO_STATE")
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok());
    s.table_state = Some(dumped.unwrap_or_else(|| {
        serde_json::from_str(include_str!("../assets/demo/chargen-coc7.json"))
            .expect("chargen fixture")
    }));
    crate::chargen::sync(s);
    s.inspector.set_open(true);
}

/// The same run with a premade opened in the builder.
pub fn chargen_build(s: &mut Studio) {
    chargen(s);
    crate::chargen::start_from_pick(s);
}

/// Rules → Table settings → Characters for Call of Cthulhu.
pub fn characters(s: &mut Studio) {
    sign_in(s, false);
    s.open_rules_book("coc7");
    s.show_screens();
    s.draft_mut("@screens.settings_tab").text = "Characters".into();
    s.inspector.set_open(true);
}

/// The library's builder with a shipped premade opened and checked.
pub fn characters_build(s: &mut Studio) {
    characters(s);
    let draft = s
        .open_book_doc()
        .and_then(|book| book.character_library.pointer("/shipped/1/draft").cloned())
        .unwrap_or_default();
    crate::chargen::author(s, "coc7", None, draft);
    crate::chargen::settle(s);
}

pub fn fight_journal(s: &mut Studio) {
    fight(s);
    s.open_journal_entry("enemies", "enemy:sealed-abomata");
}

/// A GM session played by the engine (`engine/tools/gm_demo_fixture.py`).
pub fn gm_fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../assets/demo/gm-demo.json")).expect("gm demo fixture")
}

fn gm_on(s: &mut Studio, stage: &str) {
    sign_in(s, false);
    s.enter_surface(Surface::Desk);
    s.desk_face = crate::model::DeskFace::Gm;
    let fixture = gm_fixture();
    s.table_state = Some(fixture["state"].clone());
    s.gm_world = Some(fixture["world"].clone());
    s.gm_stage(stage);
    s.fit_gm_workspace(true);
}

pub fn gm(s: &mut Studio) {
    gm_on(s, "story");
}

pub fn gm_foe(s: &mut Studio) {
    gm_on(s, "combat");
    let foe = s.gm_world.as_ref().and_then(|world| {
        world["enemies"]
            .as_array()?
            .iter()
            .find(|row| row["alive"].as_bool().unwrap_or(true))?["id"]
            .as_str()
            .map(str::to_string)
    });
    if let Some(foe) = foe {
        s.gm_pick("enemies", &foe);
    }
}

pub fn gm_place(s: &mut Studio) {
    gm_on(s, "map");
    let here = s
        .gm_world
        .as_ref()
        .and_then(|world| world["here"].as_str().map(str::to_string))
        .unwrap_or_default();
    s.gm_pick("locations", &here);
}

pub fn gm_table(s: &mut Studio) {
    gm_on(s, "table");
}

pub fn gm_battle(s: &mut Studio) {
    gm_on(s, "battle");
}

pub fn gm_notes(s: &mut Studio) {
    gm_on(s, "notes");
    let note = s
        .gm_world
        .as_ref()
        .and_then(|world| world["desk"]["notes"][0]["id"].as_str().map(str::to_string));
    s.gm_open_note(note.as_deref());
}

pub fn gm_tables(s: &mut Studio) {
    gm_on(s, "tables");
}

pub fn gm_sound(s: &mut Studio) {
    gm_on(s, "sound");
}

pub fn gm_show(s: &mut Studio) {
    gm_on(s, "show");
}

pub fn gm_player(s: &mut Studio) {
    gm_on(s, "story");
    s.fit_gm_workspace(false);
    s.desk_face = crate::model::DeskFace::Player;
}

pub fn community(s: &mut Studio) {
    sign_in(s, false);
    store(s);
    s.show_library();
    s.pick_community("demo-l1");
}

pub fn submit(s: &mut Studio) {
    sign_in(s, false);
    store(s);
    s.show_custom();
    let credits = Credits {
        designer: "Mira Holt".into(),
        author: "M. Holt".into(),
        ..Credits::default()
    };
    s.open_submit(
        "scenario",
        "lamplighter",
        "The Lamplighter's Debt",
        "A lamplighter owes a debt to the river spirits.",
        &credits,
    );
}
