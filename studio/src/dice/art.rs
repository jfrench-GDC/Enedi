//! Dicebound d4s from the dice asset pack. Each file is one mark in one state.

use rune::Icon;

static BRAWN_CRACKED: Icon = Icon::svg(
    "dicebound-brawn-cracked",
    include_str!("../../assets/dice/dicebound/brawn-cracked.svg"),
);

static BRAWN_CURSED: Icon = Icon::svg(
    "dicebound-brawn-cursed",
    include_str!("../../assets/dice/dicebound/brawn-cursed.svg"),
);

static BRAWN_DULLED: Icon = Icon::svg(
    "dicebound-brawn-dulled",
    include_str!("../../assets/dice/dicebound/brawn-dulled.svg"),
);

static BRAWN_OPEN: Icon = Icon::svg(
    "dicebound-brawn-open",
    include_str!("../../assets/dice/dicebound/brawn-open.svg"),
);

static BRAWN_PART_USED: Icon = Icon::svg(
    "dicebound-brawn-part-used",
    include_str!("../../assets/dice/dicebound/brawn-part-used.svg"),
);

static BRAWN_SPENDING: Icon = Icon::svg(
    "dicebound-brawn-spending",
    include_str!("../../assets/dice/dicebound/brawn-spending.svg"),
);

static BRAWN_USED: Icon = Icon::svg(
    "dicebound-brawn-used",
    include_str!("../../assets/dice/dicebound/brawn-used.svg"),
);

static EMPTY_CRACKED: Icon = Icon::svg(
    "dicebound-empty-cracked",
    include_str!("../../assets/dice/dicebound/empty-cracked.svg"),
);

static EMPTY_CURSED: Icon = Icon::svg(
    "dicebound-empty-cursed",
    include_str!("../../assets/dice/dicebound/empty-cursed.svg"),
);

static EMPTY_DULLED: Icon = Icon::svg(
    "dicebound-empty-dulled",
    include_str!("../../assets/dice/dicebound/empty-dulled.svg"),
);

static EMPTY_OPEN: Icon = Icon::svg(
    "dicebound-empty-open",
    include_str!("../../assets/dice/dicebound/empty-open.svg"),
);

static EMPTY_PART_USED: Icon = Icon::svg(
    "dicebound-empty-part-used",
    include_str!("../../assets/dice/dicebound/empty-part-used.svg"),
);

static EMPTY_SPENDING: Icon = Icon::svg(
    "dicebound-empty-spending",
    include_str!("../../assets/dice/dicebound/empty-spending.svg"),
);

static EMPTY_USED: Icon = Icon::svg(
    "dicebound-empty-used",
    include_str!("../../assets/dice/dicebound/empty-used.svg"),
);

static FINESSE_CRACKED: Icon = Icon::svg(
    "dicebound-finesse-cracked",
    include_str!("../../assets/dice/dicebound/finesse-cracked.svg"),
);

static FINESSE_CURSED: Icon = Icon::svg(
    "dicebound-finesse-cursed",
    include_str!("../../assets/dice/dicebound/finesse-cursed.svg"),
);

static FINESSE_DULLED: Icon = Icon::svg(
    "dicebound-finesse-dulled",
    include_str!("../../assets/dice/dicebound/finesse-dulled.svg"),
);

static FINESSE_OPEN: Icon = Icon::svg(
    "dicebound-finesse-open",
    include_str!("../../assets/dice/dicebound/finesse-open.svg"),
);

static FINESSE_PART_USED: Icon = Icon::svg(
    "dicebound-finesse-part-used",
    include_str!("../../assets/dice/dicebound/finesse-part-used.svg"),
);

static FINESSE_SPENDING: Icon = Icon::svg(
    "dicebound-finesse-spending",
    include_str!("../../assets/dice/dicebound/finesse-spending.svg"),
);

static FINESSE_USED: Icon = Icon::svg(
    "dicebound-finesse-used",
    include_str!("../../assets/dice/dicebound/finesse-used.svg"),
);

static INSIGHT_CRACKED: Icon = Icon::svg(
    "dicebound-insight-cracked",
    include_str!("../../assets/dice/dicebound/insight-cracked.svg"),
);

static INSIGHT_CURSED: Icon = Icon::svg(
    "dicebound-insight-cursed",
    include_str!("../../assets/dice/dicebound/insight-cursed.svg"),
);

static INSIGHT_DULLED: Icon = Icon::svg(
    "dicebound-insight-dulled",
    include_str!("../../assets/dice/dicebound/insight-dulled.svg"),
);

static INSIGHT_OPEN: Icon = Icon::svg(
    "dicebound-insight-open",
    include_str!("../../assets/dice/dicebound/insight-open.svg"),
);

static INSIGHT_PART_USED: Icon = Icon::svg(
    "dicebound-insight-part-used",
    include_str!("../../assets/dice/dicebound/insight-part-used.svg"),
);

static INSIGHT_SPENDING: Icon = Icon::svg(
    "dicebound-insight-spending",
    include_str!("../../assets/dice/dicebound/insight-spending.svg"),
);

static INSIGHT_USED: Icon = Icon::svg(
    "dicebound-insight-used",
    include_str!("../../assets/dice/dicebound/insight-used.svg"),
);

static VISION_CRACKED: Icon = Icon::svg(
    "dicebound-vision-cracked",
    include_str!("../../assets/dice/dicebound/vision-cracked.svg"),
);

static VISION_CURSED: Icon = Icon::svg(
    "dicebound-vision-cursed",
    include_str!("../../assets/dice/dicebound/vision-cursed.svg"),
);

static VISION_DULLED: Icon = Icon::svg(
    "dicebound-vision-dulled",
    include_str!("../../assets/dice/dicebound/vision-dulled.svg"),
);

static VISION_OPEN: Icon = Icon::svg(
    "dicebound-vision-open",
    include_str!("../../assets/dice/dicebound/vision-open.svg"),
);

static VISION_PART_USED: Icon = Icon::svg(
    "dicebound-vision-part-used",
    include_str!("../../assets/dice/dicebound/vision-part-used.svg"),
);

static VISION_SPENDING: Icon = Icon::svg(
    "dicebound-vision-spending",
    include_str!("../../assets/dice/dicebound/vision-spending.svg"),
);

static VISION_USED: Icon = Icon::svg(
    "dicebound-vision-used",
    include_str!("../../assets/dice/dicebound/vision-used.svg"),
);

/// The supplied d4 for a face mark (`brawn`, `finesse`, `vision`, `insight`, `empty`)
/// and a state (`open`, `part-used`, `spending`, `used`, `cracked`, `dulled`, `cursed`).
pub fn dicebound_face(mark: &str, state: &str) -> &'static Icon {
    match (mark, state) {
        ("brawn", "cracked") => &BRAWN_CRACKED,
        ("brawn", "cursed") => &BRAWN_CURSED,
        ("brawn", "dulled") => &BRAWN_DULLED,
        ("brawn", "open") => &BRAWN_OPEN,
        ("brawn", "part-used") => &BRAWN_PART_USED,
        ("brawn", "spending") => &BRAWN_SPENDING,
        ("brawn", "used") => &BRAWN_USED,
        ("empty", "cracked") => &EMPTY_CRACKED,
        ("empty", "cursed") => &EMPTY_CURSED,
        ("empty", "dulled") => &EMPTY_DULLED,
        ("empty", "open") => &EMPTY_OPEN,
        ("empty", "part-used") => &EMPTY_PART_USED,
        ("empty", "spending") => &EMPTY_SPENDING,
        ("empty", "used") => &EMPTY_USED,
        ("finesse", "cracked") => &FINESSE_CRACKED,
        ("finesse", "cursed") => &FINESSE_CURSED,
        ("finesse", "dulled") => &FINESSE_DULLED,
        ("finesse", "open") => &FINESSE_OPEN,
        ("finesse", "part-used") => &FINESSE_PART_USED,
        ("finesse", "spending") => &FINESSE_SPENDING,
        ("finesse", "used") => &FINESSE_USED,
        ("insight", "cracked") => &INSIGHT_CRACKED,
        ("insight", "cursed") => &INSIGHT_CURSED,
        ("insight", "dulled") => &INSIGHT_DULLED,
        ("insight", "open") => &INSIGHT_OPEN,
        ("insight", "part-used") => &INSIGHT_PART_USED,
        ("insight", "spending") => &INSIGHT_SPENDING,
        ("insight", "used") => &INSIGHT_USED,
        ("vision", "cracked") => &VISION_CRACKED,
        ("vision", "cursed") => &VISION_CURSED,
        ("vision", "dulled") => &VISION_DULLED,
        ("vision", "open") => &VISION_OPEN,
        ("vision", "part-used") => &VISION_PART_USED,
        ("vision", "spending") => &VISION_SPENDING,
        ("vision", "used") => &VISION_USED,
        _ => &EMPTY_OPEN,
    }
}
