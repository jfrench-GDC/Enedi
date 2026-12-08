//! Gothic marks for the studio nav. Same slot as a kit glyph: 16-point SVG in `currentColor`.

use rune::Icon;

/// Enedi wedge-die — three cuneiform-inspired wedges; gaps read as a d4.
/// `view: 16` so it sits in the same icon slot as the other sidebar marks.
pub static ENEDI: Icon = Icon {
    name: "enedi-mark",
    view: 16.0,
    body: concat!(
        r#"<path fill="currentColor" d="M6.08 2.61Q6.26 2.21 6.30 2.64L6.88 8.53Q6.91 8.85 6.72 8.64L6.42 8.29Q6.25 8.10 6.06 8.31L4.79 9.80L1.46 13.25Q1.20 13.50 1.35 13.18Z"/>"#,
        r#"<path fill="currentColor" d="M7.29 2.64Q7.20 2.32 7.43 2.60L14.58 12.00Q14.83 12.34 14.45 12.18L8.97 9.72Q8.72 9.59 8.93 9.42L9.38 9.06Q9.55 8.92 9.42 8.72L8.31 6.84Z"/>"#,
        r#"<path fill="currentColor" d="M2.19 13.71L7.23 10.25Q7.48 10.08 7.40 10.38L7.14 10.91Q7.02 11.17 7.36 11.21L9.22 11.36L14.10 12.79Q14.45 12.90 14.09 12.94L2.24 13.94Q1.88 13.97 2.19 13.71Z"/>"#,
    ),
};

pub static LANTERN: Icon = Icon {
    name: "dm-lantern",
    view: 16.0,
    body: r#"<path d="M6.2 1.6h3.6M8 1.6v1.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M5.2 4.2h5.6l-.9 6.2H6.1z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M6.4 4.2c.3-1 1-1.6 1.6-1.6s1.3.6 1.6 1.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M8 6.1v2.1" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M6.2 11.6h3.6l-.5 1.6h-2.6z" fill="currentColor"/>"#,
};

pub static SEAL: Icon = Icon {
    name: "dm-seal",
    view: 16.0,
    body: r#"<path d="M2.4 4.2h11.2v8.2H2.4z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M2.4 4.2 8 8.6l5.6-4.4" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><circle cx="8" cy="8.1" r="1.45" fill="currentColor"/>"#,
};

pub static CREST: Icon = Icon {
    name: "dm-crest",
    view: 16.0,
    body: r#"<path d="M8 1.7 13 3.6v4.2c0 2.8-2.1 4.6-5 5.6-2.9-1-5-2.8-5-5.6V3.6z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M8 5.1v4.4M6.1 6.6h3.8" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static MAP: Icon = Icon {
    name: "dm-map",
    view: 16.0,
    body: r#"<path d="M2.2 3.6 5.6 2.2l4.2 1.6 4-1.4v10.2l-4 1.4-4.2-1.6-3.4 1.4z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M5.6 2.2v10.2M9.8 3.8v10.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static TOME: Icon = Icon {
    name: "dm-tome",
    view: 16.0,
    body: r#"<path d="M3.2 2.6h6.4c1.3 0 2.4.7 2.4 1.8v8.8H5.6c-1.3 0-2.4-.6-2.4-1.6z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M5.6 2.6v9" stroke="currentColor" stroke-width="1.25"/><path d="M7.6 5.6h2.6M7.6 7.6h2.1" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static CHEST: Icon = Icon {
    name: "dm-chest",
    view: 16.0,
    body: r#"<path d="M2.6 7.4h10.8v5.6H2.6z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M3.2 7.4c.2-2.2 2.1-3.6 4.8-3.6s4.6 1.4 4.8 3.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M2.6 9.6h10.8" stroke="currentColor" stroke-width="1.25"/><circle cx="8" cy="11" r=".85" fill="currentColor"/>"#,
};

pub static QUILL: Icon = Icon {
    name: "dm-quill",
    view: 16.0,
    body: r#"<path d="M13 2.2C9.6 3.2 6.4 6.6 4.4 11.2L2.4 13.8l2.4-.7c.5-2.2 1.8-4.4 3.8-6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/><path d="M10.4 4.2c-1.3 1.6-2.4 3.4-3 5.4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static BLADE: Icon = Icon {
    name: "dm-blade",
    view: 16.0,
    body: r#"<path d="M9.8 1.8 3.4 11.2h2.3L11.6 2.6z" fill="currentColor"/><path d="M3.2 12.2h4.2M4.4 13.8h2.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static CHAINED_TOME: Icon = Icon {
    name: "dm-chained-tome",
    view: 16.0,
    body: r#"<path d="M2.4 3h6.2c1.2 0 2.2.6 2.2 1.6v8.2H4.6c-1.2 0-2.2-.5-2.2-1.4z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M4.6 3v8.4" stroke="currentColor" stroke-width="1.25"/><circle cx="12.5" cy="6.1" r="1.15" stroke="currentColor" stroke-width="1.15"/><circle cx="12.5" cy="9" r="1.15" stroke="currentColor" stroke-width="1.15"/>"#,
};

pub static QUILL_SEAL: Icon = Icon {
    name: "dm-quill-seal",
    view: 16.0,
    body: r#"<path d="M11.2 1.8C8.6 2.6 6.2 5.2 4.8 8.6L3.2 10.8l2-.6c.4-1.6 1.3-3.2 2.8-4.4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/><circle cx="11.4" cy="11.2" r="2.15" stroke="currentColor" stroke-width="1.25"/><path d="M11.4 10.1v2.2M10.3 11.2h2.2" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/>"#,
};

pub static VAULT: Icon = Icon {
    name: "dm-vault",
    view: 16.0,
    body: r#"<path d="M3.2 13.6V7.4a4.8 4.8 0 0 1 9.6 0v6.2" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M3.2 13.6h9.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><circle cx="8" cy="9" r="1.05" fill="currentColor"/><path d="M8 10v1.7" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static FACE_BRAWN: Icon = Icon {
    name: "face-brawn",
    view: 24.0,
    body: r#"<path d="M8.2 11.2V8.6c0-.9.7-1.6 1.6-1.6h.2" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/><path d="M10.4 11.2V7.4c0-.9.7-1.6 1.6-1.6s1.6.7 1.6 1.6v3.8" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/><path d="M13.8 11.2V8.2c0-.9.7-1.6 1.6-1.6h.3c.9 0 1.5.7 1.5 1.5v5.4c0 2.8-2 5.1-4.7 5.6-2.2.4-4.3-.6-5.3-2.4L6 14.2c-.4-.7-.2-1.6.5-2 .7-.4 1.5-.2 2 .4l.7.9z" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static FACE_FINESSE: Icon = Icon {
    name: "face-finesse",
    view: 24.0,
    body: r#"<path d="M12 3.2v11.4" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round"/><path d="M9.4 8.2h5.2" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round"/><path d="M10.2 14.6h3.6L12 20.4z" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linejoin="round"/><path d="M8.6 5.4 12 3.2l3.4 2.2" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linejoin="round"/>"#,
};

pub static FACE_VISION: Icon = Icon {
    name: "face-vision",
    view: 24.0,
    body: r#"<path d="M2.8 12s3.4-5.2 9.2-5.2S21.2 12 21.2 12s-3.4 5.2-9.2 5.2S2.8 12 2.8 12z" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linejoin="round"/><circle cx="12" cy="12" r="2.5" stroke="currentColor" fill="none" stroke-width="1.75"/><path d="M12 6.8V4.8M7.2 8.2 5.8 6.8M16.8 8.2l1.4-1.4" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round"/>"#,
};

const FACE_WILL_BODY: &str = r#"<path d="M12 3.2 19 6.2v5c0 4.6-3 7.8-7 9.4-4-1.6-7-4.8-7-9.4v-5z" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linejoin="round"/><path d="M12 8v6.4M9.2 11.2h5.6" stroke="currentColor" fill="none" stroke-width="1.75" stroke-linecap="round"/>"#;

/// Will / Insight face mark (same crest used when the book still said Resolve).
pub static FACE_INSIGHT: Icon = Icon {
    name: "face-insight",
    view: 24.0,
    body: FACE_WILL_BODY,
};

/// Older book name for Insight — keep the mark so legacy faces still paint.
pub static FACE_RESOLVE: Icon = Icon {
    name: "face-resolve",
    view: 24.0,
    body: FACE_WILL_BODY,
};

pub static FACE_EMPTY: Icon = Icon {
    name: "face-empty",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="5.5" stroke="currentColor" fill="none" stroke-width="1.75" opacity="0.55"/>"#,
};

pub static RAIL_PLAY: Icon = Icon {
    name: "rail-play",
    view: 24.0,
    body: r#"<path d="M12 2.4 19.2 6.8v10.4L12 21.6 4.8 17.2V6.8z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M12 2.4v19.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M4.8 6.8 12 11.4 19.2 6.8" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M4.8 17.2 12 11.4 19.2 17.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M9.6 9.7 12 8.3l2.4 1.4v2.8L12 13.9l-2.4-1.4z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

pub static RAIL_YOU: Icon = Icon {
    name: "rail-you",
    view: 24.0,
    body: r#"<path d="M12 2.6c-3.9 0-6.7 2.8-6.7 6.4 0 2.4 1.1 3.9 2.3 5V16.6c0 .7.5 1.2 1.2 1.2h1l.7 2.6h3l.7-2.6h1c.7 0 1.2-.5 1.2-1.2v-2.6c1.2-1.1 2.3-2.6 2.3-5 0-3.6-2.8-6.4-6.7-6.4z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><ellipse cx="9.15" cy="9.15" rx="1.55" ry="1.75" stroke="currentColor" fill="none" stroke-width="1.5"/><ellipse cx="14.85" cy="9.15" rx="1.55" ry="1.75" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M12 10.4 10.9 12.8h2.2z" fill="currentColor" stroke="none"/><path d="M9.3 15.4h5.4M10.2 15.4v1.7M12 15.4v1.7M13.8 15.4v1.7" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static RAIL_PACK: Icon = Icon {
    name: "rail-pack",
    view: 24.0,
    body: r#"<path d="M5.4 10.6h13.2l1.1 10H4.3z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M5.4 10.6c.2-1.3 1.8-2.5 3.4-2.5h6.4c1.6 0 3.2 1.2 3.4 2.5" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M8.2 8.1V6.5c0-2.1 1.7-3.5 3.8-3.5s3.8 1.4 3.8 3.5v1.6" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M5.4 13.2h13.2" stroke="currentColor" fill="none" stroke-width="1.5"/><rect x="11" y="14.4" width="2" height="2.6" rx=".3" stroke="currentColor" fill="none" stroke-width="1.5"/>"#,
};

pub static RAIL_JOURNAL: Icon = Icon {
    name: "rail-journal",
    view: 24.0,
    body: r#"<path d="M6.2 3.5h10.2c1.1 0 1.9.8 1.9 1.9v13.2c0 1.1-.8 1.9-1.9 1.9H6.2c-1.1 0-1.9-.8-1.9-1.9V5.4c0-1.1.8-1.9 1.9-1.9z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M8.4 7.4h7.2M8.4 10.6h7.2M8.4 13.8h4.8" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M6.2 3.5v17" stroke="currentColor" fill="none" stroke-width="1.5"/>"#,
};

pub static RAIL_HANDS: Icon = Icon {
    name: "rail-hands",
    view: 24.0,
    body: r#"<path d="M9.1 11.4V5.8a1.4 1.4 0 0 1 2.8 0v5.6" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M11.9 11.4V4.6a1.4 1.4 0 0 1 2.8 0v6.8" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M14.7 11.5V6.4a1.4 1.4 0 0 1 2.8 0v6.4" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M8 12.2V9a1.4 1.4 0 0 0-2.8 0v5.4c0 4.2 3.2 7.2 7.3 7.2h1c3.7 0 6.3-2.7 6.3-6.3v-3.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M17.2 12.6c1.2.3 2.7.9 3.2 2.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// Table sound, on.
pub static SPEAKER: Icon = Icon {
    name: "speaker",
    view: 24.0,
    body: r#"<path d="M5 9.5h3.2L12.5 6.2v11.6L8.2 14.5H5z" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linejoin="round"/><path d="M15.6 9.4a3.4 3.4 0 0 0 0 5.2M18.4 7.2a5.6 5.6 0 0 0 0 9.6" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linecap="round"/>"#,
};

/// Table sound, muted.
pub static SPEAKER_OFF: Icon = Icon {
    name: "speaker-off",
    view: 24.0,
    body: r#"<path d="M5 9.5h3.2L12.5 6.2v11.6L8.2 14.5H5z" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linejoin="round"/><path d="M16 8.8 20.4 14.2M20.4 8.8 16 14.2" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linecap="round"/>"#,
};

/// Composer dictate control.
pub static MIC: Icon = Icon {
    name: "mic",
    view: 24.0,
    body: r#"<path d="M12 3.5a3.2 3.2 0 0 0-3.2 3.2v5.1a3.2 3.2 0 1 0 6.4 0V6.7A3.2 3.2 0 0 0 12 3.5z" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linejoin="round"/><path d="M6.8 11.4a5.2 5.2 0 0 0 10.4 0M12 16.6v3.9" stroke="currentColor" fill="none" stroke-width="1.6" stroke-linecap="round"/>"#,
};

pub static JOURNAL_SCENARIO: Icon = Icon {
    name: "journal-scenario",
    view: 24.0,
    body: r#"<path d="M5 20V5.8l7-2.3 7 2.3V20" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M12 3.5v16.5" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M8 9h2.2M8 12h2.2M13.8 9H16M13.8 12H16" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static JOURNAL_LOCATIONS: Icon = Icon {
    name: "journal-locations",
    view: 24.0,
    body: r#"<path d="M5 20V10.2L12 4l7 6.2V20" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M9.2 20v-5.2c0-1.6 1.1-2.6 2.8-2.6s2.8 1 2.8 2.6V20" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M5 10.2h14" stroke="currentColor" fill="none" stroke-width="1.5"/>"#,
};

pub static JOURNAL_EVIDENCE: Icon = Icon {
    name: "journal-evidence",
    view: 24.0,
    body: r#"<circle cx="10.5" cy="10.5" r="5.2" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M14.4 14.4 19 19" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><path d="M8.4 10.5h4.2M10.5 8.4v4.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static JOURNAL_ENEMIES: Icon = Icon {
    name: "journal-enemies",
    view: 24.0,
    body: r#"<path d="M8.2 4.5 5.5 7.2l5.8 5.8 1.4-1.4z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M15.8 4.5 18.5 7.2l-5.8 5.8-1.4-1.4z" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linejoin="round"/><path d="M12 13.5v6M9.5 19.5h5" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static JOURNAL_HELP: Icon = Icon {
    name: "journal-help",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="8.2" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M12 10.8v5.2" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round"/><circle cx="12" cy="7.8" r=".9" fill="currentColor" stroke="none"/>"#,
};

pub static GEAR: Icon = Icon {
    name: "dm-gear",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.15" stroke="currentColor" stroke-width="1.25"/><path d="M8 1.7v1.7M8 12.6v1.7M1.7 8h1.7M12.6 8h1.7M3.5 3.5l1.2 1.2M11.3 11.3l1.2 1.2M12.5 3.5l-1.2 1.2M4.7 11.3l-1.2 1.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static SCROLL: Icon = Icon {
    name: "dm-scroll",
    view: 16.0,
    body: r#"<path d="M5.2 3.2h6.2c.9 0 1.6.6 1.6 1.4v6.4c0 .8-.7 1.4-1.6 1.4H5.6" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M5.2 3.2c-.9 0-1.6.5-1.6 1.2S4.3 5.6 5.2 5.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M5.2 10.4c-.9 0-1.6.5-1.6 1.2s.7 1.2 1.6 1.2H13" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M7 6.6h4M7 8.6h2.8" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

/// Arched doorway — connections between places.
pub static DOOR: Icon = Icon {
    name: "dm-door",
    view: 16.0,
    body: r#"<path d="M4.2 14.2V5.4c0-1.6 1.4-3 3.8-3s3.8 1.4 3.8 3v8.8" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M4.2 14.2h7.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M8 5.2v9" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><circle cx="10.4" cy="9.2" r=".7" fill="currentColor"/>"#,
};

/// Hourglass — place clocks and timed beats.
pub static HOURGLASS: Icon = Icon {
    name: "dm-hourglass",
    view: 16.0,
    body: r#"<path d="M4.2 2.4h7.6M4.2 13.6h7.6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/><path d="M5 2.4v1.4c0 1.6 1.2 2.6 3 3.4-1.8.8-3 1.8-3 3.4v1.4M11 2.4v1.4c0 1.6-1.2 2.6-3 3.4 1.8.8 3 1.8 3 3.4v1.4" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M6.4 11.4h3.2" stroke="currentColor" stroke-width="1.15" stroke-linecap="round"/>"#,
};

/// Three outcome marks — fail / partial / open.
pub static OUTCOMES: Icon = Icon {
    name: "dm-outcomes",
    view: 16.0,
    body: r#"<path d="M3.2 11.6 5.6 4.8 8 11.6z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M7.2 11.6 9.6 4.8 12 11.6z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M4.4 8.8h7.2" stroke="currentColor" stroke-width="1.15" stroke-linecap="round"/><circle cx="5.6" cy="13.2" r=".75" fill="currentColor"/><circle cx="8" cy="13.2" r=".75" fill="currentColor"/><circle cx="10.4" cy="13.2" r=".75" fill="currentColor"/>"#,
};

/// Trash can — remove from draft / delete row.
pub static TRASH: Icon = Icon {
    name: "dm-trash",
    view: 16.0,
    body: r#"<path d="M3.5 4.5h9M6.2 4.5V3.3h3.6v1.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/><path d="M5.2 4.5l.55 8.3h4.5L10.8 4.5" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M7 7v4M9 7v4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};
