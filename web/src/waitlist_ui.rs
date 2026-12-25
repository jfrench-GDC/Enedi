//! Full waitlist questionnaire. Markup classes stay in the page stylesheet.

#![cfg(target_arch = "wasm32")]

use serde_json::{json, Map, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement};

use crate::bind::{self, by_id, query_all, set_html, set_text};
use crate::html::esc;
use crate::waitlist::{
    open_view, research_payload, signup_payload, signup_problem, submit_action, SubmitAction,
    CONSENT_ID,
};

const PROGRESS_KEY: &str = "enedi.waitlist.progress.v2";
const PRICE_NOTE: &str =
    "Illustrative pricing for market research. Nothing is on sale and nothing here is a commitment.";
const PROPOSITION_TAGLINE: &str = "Play for free. Create with Studio.";
const PROPOSITION: &str = "Enedi Play will be free for everyone, including local AI-powered adventures. Enedi Studio gives creators the tools to design, publish and sell their own tabletop RPGs.";
const PRIVACY_TEXT: &str = "We use your answers to shape Enedi and email you about access. You can ask us to remove your details at any time.";
const PRIVACY_PENDING: &str =
    "There isn't a privacy page or a removal form yet. Both will be in place before launch.";

thread_local! {
    static STATE: std::cell::RefCell<Form> = std::cell::RefCell::new(Form::default());
}

#[derive(Default)]
struct Form {
    answers: Map<String, Value>,
    current: String,
    phase: String,
    signup: String,
    research: String,
    via: String,
    seen: Vec<String>,
    respondent: String,
}

#[derive(Clone, Copy)]
enum When {
    Always,
    Player,
    Gm,
    Designer,
    Sells,
}

struct Opt {
    v: &'static str,
    label: &'static str,
}

struct Question {
    id: &'static str,
    kind: &'static str,
    label: &'static str,
    hint: &'static str,
    when: When,
    required: bool,
    options: &'static [Opt],
    layout: &'static str,
}

struct Step {
    id: &'static str,
    kicker: &'static str,
    title: &'static str,
    tagline: &'static str,
    lead: &'static str,
    note: &'static str,
    prices: bool,
    honeypot: bool,
    questions: &'static [Question],
}

const ROLES: &[Opt] = &[
    Opt {
        v: "player",
        label: "Player",
    },
    Opt {
        v: "gm",
        label: "Game Master",
    },
    Opt {
        v: "designer",
        label: "Designer or publisher",
    },
];
const YES: &[Opt] = &[
    Opt {
        v: "yes",
        label: "Yes",
    },
    Opt {
        v: "maybe",
        label: "Maybe",
    },
    Opt {
        v: "no",
        label: "No",
    },
];
const YES_NS: &[Opt] = &[
    Opt {
        v: "yes",
        label: "Yes",
    },
    Opt {
        v: "maybe",
        label: "Maybe",
    },
    Opt {
        v: "no",
        label: "No",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
];

const JOIN: &[Question] = &[
    Question { id: "email", kind: "email", label: "Email address", hint: "", when: When::Always, required: true, options: &[], layout: "" },
    Question { id: "roles", kind: "checkbox", label: "Which of these describe you?", hint: "Choose all that apply.", when: When::Always, required: true, options: ROLES, layout: "" },
    Question { id: "consent_email", kind: "check", label: "Email me about access to Enedi.", hint: "We use your email only to tell you about access to Enedi and, if you choose to help with the research, to follow up on it.", when: When::Always, required: true, options: &[], layout: "" },
    Question { id: "privacy", kind: "privacy", label: "", hint: "", when: When::Always, required: false, options: &[], layout: "" },
];

const SHAPE: &[Question] = &[
    Question {
        id: "use_for",
        kind: "checkbox",
        label: "What would you most want to use Enedi for?",
        hint: "Choose any.",
        when: When::Always,
        required: false,
        options: &[
            Opt {
                v: "play_friends",
                label: "Playing with friends",
            },
            Opt {
                v: "run_games",
                label: "Running games as a Game Master",
            },
            Opt {
                v: "ai_gm",
                label: "Playing with an AI Game Master",
            },
            Opt {
                v: "design",
                label: "Designing my own games or adventures",
            },
            Opt {
                v: "publish",
                label: "Publishing what I make",
            },
            Opt {
                v: "exploring",
                label: "Just exploring",
            },
        ],
        layout: "",
    },
    Question {
        id: "h_player",
        kind: "heading",
        label: "For players",
        hint: "",
        when: When::Player,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "player_purchase_frequency",
        kind: "radio",
        label: "How often do you buy tabletop RPG content?",
        hint: "",
        when: When::Player,
        required: false,
        options: &[
            Opt {
                v: "never",
                label: "Never",
            },
            Opt {
                v: "few_per_year",
                label: "A few times a year",
            },
            Opt {
                v: "monthly",
                label: "Monthly",
            },
            Opt {
                v: "weekly_plus",
                label: "Weekly or more",
            },
        ],
        layout: "",
    },
    Question {
        id: "player_buy_community",
        kind: "radio",
        label: "Would you buy content made by the community?",
        hint: "",
        when: When::Player,
        required: false,
        options: YES,
        layout: "",
    },
    Question {
        id: "player_create_adventures",
        kind: "radio",
        label: "Would you consider creating your own adventures?",
        hint: "",
        when: When::Player,
        required: false,
        options: YES,
        layout: "",
    },
    Question {
        id: "h_gm",
        kind: "heading",
        label: "For Game Masters",
        hint: "",
        when: When::Gm,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "gm_sell",
        kind: "radio",
        label: "Would you sell adventures you've created?",
        hint: "",
        when: When::Gm,
        required: false,
        options: YES,
        layout: "",
    },
    Question {
        id: "h_designer",
        kind: "heading",
        label: "For designers and publishers",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "designer_create",
        kind: "checkbox",
        label: "What would you make with Studio?",
        hint: "Choose any.",
        when: When::Designer,
        required: false,
        options: &[
            Opt {
                v: "rpg",
                label: "A complete RPG",
            },
            Opt {
                v: "adventures",
                label: "Adventures",
            },
            Opt {
                v: "campaigns",
                label: "Campaigns",
            },
            Opt {
                v: "packs",
                label: "Art, music or sound packs",
            },
            Opt {
                v: "not_sure",
                label: "Not sure yet",
            },
        ],
        layout: "",
    },
];

const PRICE_RPG: &[Opt] = &[
    Opt {
        v: "wouldnt_buy",
        label: "I wouldn't buy this",
    },
    Opt {
        v: "lt_5",
        label: "Under £5",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_20",
        label: "£10 to £19.99",
    },
    Opt {
        v: "20_35",
        label: "£20 to £34.99",
    },
    Opt {
        v: "gte_35",
        label: "£35 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_ADV: &[Opt] = &[
    Opt {
        v: "wouldnt_buy",
        label: "I wouldn't buy this",
    },
    Opt {
        v: "lt_2",
        label: "Under £2",
    },
    Opt {
        v: "2_5",
        label: "£2 to £4.99",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_20",
        label: "£10 to £19.99",
    },
    Opt {
        v: "gte_20",
        label: "£20 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_CAMP: &[Opt] = &[
    Opt {
        v: "wouldnt_buy",
        label: "I wouldn't buy this",
    },
    Opt {
        v: "lt_10",
        label: "Under £10",
    },
    Opt {
        v: "10_20",
        label: "£10 to £19.99",
    },
    Opt {
        v: "20_35",
        label: "£20 to £34.99",
    },
    Opt {
        v: "35_60",
        label: "£35 to £59.99",
    },
    Opt {
        v: "gte_60",
        label: "£60 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_SUB: &[Opt] = &[
    Opt {
        v: "none",
        label: "None. I wouldn't subscribe",
    },
    Opt {
        v: "lt_5",
        label: "Under £5",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_15",
        label: "£10 to £14.99",
    },
    Opt {
        v: "15_25",
        label: "£15 to £24.99",
    },
    Opt {
        v: "gte_25",
        label: "£25 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_PACK: &[Opt] = PRICE_ADV;
const PRICE_SFX: &[Opt] = &[
    Opt {
        v: "wouldnt_buy",
        label: "I wouldn't buy this",
    },
    Opt {
        v: "lt_1",
        label: "Under £1",
    },
    Opt {
        v: "1_3",
        label: "£1 to £2.99",
    },
    Opt {
        v: "3_5",
        label: "£3 to £4.99",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "gte_10",
        label: "£10 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_SCEN: &[Opt] = &[
    Opt {
        v: "wouldnt_buy",
        label: "I wouldn't buy this",
    },
    Opt {
        v: "lt_5",
        label: "Under £5",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_20",
        label: "£10 to £19.99",
    },
    Opt {
        v: "20_40",
        label: "£20 to £39.99",
    },
    Opt {
        v: "gte_40",
        label: "£40 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_AUTH: &[Opt] = &[
    Opt {
        v: "none",
        label: "None",
    },
    Opt {
        v: "lt_5",
        label: "Under £5",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_25",
        label: "£10 to £24.99",
    },
    Opt {
        v: "25_50",
        label: "£25 to £49.99",
    },
    Opt {
        v: "50_100",
        label: "£50 to £99.99",
    },
    Opt {
        v: "gte_100",
        label: "£100 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const PRICE_SELL_RPG: &[Opt] = &[
    Opt {
        v: "lt_5",
        label: "Under £5",
    },
    Opt {
        v: "5_10",
        label: "£5 to £9.99",
    },
    Opt {
        v: "10_20",
        label: "£10 to £19.99",
    },
    Opt {
        v: "20_35",
        label: "£20 to £34.99",
    },
    Opt {
        v: "35_60",
        label: "£35 to £59.99",
    },
    Opt {
        v: "gte_60",
        label: "£60 or more",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];
const COMMISSION: &[Opt] = &[
    Opt {
        v: "10",
        label: "10%",
    },
    Opt {
        v: "15",
        label: "15%",
    },
    Opt {
        v: "20",
        label: "20%",
    },
    Opt {
        v: "25",
        label: "25%",
    },
    Opt {
        v: "30",
        label: "30%",
    },
    Opt {
        v: "none_acceptable",
        label: "None is acceptable",
    },
    Opt {
        v: "not_sure",
        label: "Not sure",
    },
    Opt {
        v: "prefer_not_to_say",
        label: "Prefer not to say",
    },
];

const PRICING: &[Question] = &[
    Question { id: "market_categories", kind: "checkbox", label: "What would you most want to find in a marketplace?", hint: "Choose any.", when: When::Always, required: false, options: &[
        Opt { v: "rpgs", label: "Complete RPGs" },
        Opt { v: "adventures", label: "Adventures" },
        Opt { v: "campaigns", label: "Campaigns" },
        Opt { v: "artwork", label: "Artwork packs" },
        Opt { v: "music", label: "Music packs" },
        Opt { v: "sound_effects", label: "Sound effects packs" },
        Opt { v: "scenarios", label: "Scenario packs" },
    ], layout: "" },
    Question { id: "h_player_price", kind: "heading", label: "For players", hint: "", when: When::Player, required: false, options: &[], layout: "" },
    Question { id: "player_price_rpg", kind: "select", label: "What would you pay for a complete playable RPG?", hint: "", when: When::Player, required: false, options: PRICE_RPG, layout: "" },
    Question { id: "player_price_adventure", kind: "select", label: "What would you pay for an adventure?", hint: "", when: When::Player, required: false, options: PRICE_ADV, layout: "" },
    Question { id: "player_price_campaign", kind: "select", label: "What would you pay for a full campaign?", hint: "", when: When::Player, required: false, options: PRICE_CAMP, layout: "" },
    Question { id: "h_gm_price", kind: "heading", label: "For Game Masters", hint: "", when: When::Gm, required: false, options: &[], layout: "" },
    Question { id: "gm_subscribe", kind: "radio", label: "Would you subscribe to create your own campaigns?", hint: "", when: When::Gm, required: false, options: YES_NS, layout: "" },
    Question { id: "gm_subscription_price", kind: "select", label: "What monthly subscription would you consider reasonable?", hint: "", when: When::Gm, required: false, options: PRICE_SUB, layout: "" },
    Question { id: "gm_subscription_mode", kind: "radio", label: "Would you subscribe continuously, or only while you prepare adventures?", hint: "", when: When::Gm, required: false, options: &[
        Opt { v: "continuous", label: "Continuously" },
        Opt { v: "while_preparing", label: "Only while preparing adventures" },
        Opt { v: "not_sure", label: "Not sure" },
    ], layout: "" },
    Question { id: "gm_pack_intro", kind: "info", label: "What would you pay for one pack of each kind?", hint: "", when: When::Gm, required: false, options: &[], layout: "" },
    Question { id: "gm_price_artwork", kind: "select", label: "Artwork pack", hint: "", when: When::Gm, required: false, options: PRICE_PACK, layout: "" },
    Question { id: "gm_price_music", kind: "select", label: "Music pack", hint: "", when: When::Gm, required: false, options: PRICE_PACK, layout: "" },
    Question { id: "gm_price_sound_effects", kind: "select", label: "Sound effects pack", hint: "", when: When::Gm, required: false, options: PRICE_SFX, layout: "" },
    Question { id: "gm_price_scenario", kind: "select", label: "Scenario pack", hint: "", when: When::Gm, required: false, options: PRICE_SCEN, layout: "" },
    Question { id: "h_designer_price", kind: "heading", label: "For designers and publishers", hint: "", when: When::Designer, required: false, options: &[], layout: "" },
    Question { id: "designer_authoring_price", kind: "select", label: "What would you pay monthly for unrestricted authoring?", hint: "", when: When::Designer, required: false, options: PRICE_AUTH, layout: "" },
    Question { id: "designer_expected_price_rpg", kind: "select", label: "What price would you expect to charge for a complete RPG?", hint: "", when: When::Designer, required: false, options: PRICE_SELL_RPG, layout: "" },
    Question { id: "designer_expected_price_adventure", kind: "select", label: "What price would you expect to charge for an adventure?", hint: "", when: When::Designer, required: false, options: PRICE_ADV, layout: "" },
    Question { id: "designer_higher_sub_lower_commission", kind: "radio", label: "Would you pay a higher subscription for a lower commission?", hint: "", when: When::Designer, required: false, options: YES_NS, layout: "" },
    Question { id: "h_selling", kind: "heading", label: "If you sell content on Enedi", hint: "", when: When::Sells, required: false, options: &[], layout: "" },
    Question { id: "commission_structure", kind: "radio", label: "Which commission structure would you prefer?", hint: "", when: When::Sells, required: false, options: &[
        Opt { v: "subscription_only", label: "A monthly plan, and I keep my sales" },
        Opt { v: "commission_only", label: "Commission on sales, no monthly plan" },
        Opt { v: "both", label: "A lower plan price plus a lower commission" },
        Opt { v: "not_sure", label: "Not sure" },
        Opt { v: "prefer_not_to_say", label: "Prefer not to say" },
    ], layout: "" },
    Question { id: "commission_accepted", kind: "radio", label: "What commission would you accept without a subscription?", hint: "", when: When::Sells, required: false, options: COMMISSION, layout: "grid" },
    Question { id: "pricing_plan", kind: "plans", label: "Imagine you sell £250 of content through Enedi each month. Which plan would you choose?", hint: "Different people see different prices and commissions, so your answer helps us compare them.", when: When::Sells, required: false, options: &[
        Opt { v: "none", label: "None of these" },
        Opt { v: "wouldnt_sell", label: "I wouldn't sell content" },
        Opt { v: "not_sure", label: "Not sure" },
        Opt { v: "prefer_not_to_say", label: "Prefer not to say" },
    ], layout: "" },
];

const BACKGROUND: &[Question] = &[
    Question {
        id: "h_designer_bg",
        kind: "heading",
        label: "For designers and publishers",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "designer_publishing_activity",
        kind: "checkbox",
        label: "What do you publish today?",
        hint: "Choose any.",
        when: When::Designer,
        required: false,
        options: &[
            Opt {
                v: "nothing_yet",
                label: "Nothing yet",
            },
            Opt {
                v: "free_pdf",
                label: "Free PDFs",
            },
            Opt {
                v: "paid_pdf",
                label: "Paid PDFs",
            },
            Opt {
                v: "print",
                label: "Printed books",
            },
            Opt {
                v: "vtt",
                label: "Virtual tabletop modules",
            },
            Opt {
                v: "prefer_not_to_say",
                label: "Prefer not to say",
            },
        ],
        layout: "",
    },
    Question {
        id: "designer_monthly_revenue",
        kind: "select",
        label: "What is your current monthly revenue from tabletop products?",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[
            Opt {
                v: "none_yet",
                label: "None yet",
            },
            Opt {
                v: "lt_100",
                label: "Under £100",
            },
            Opt {
                v: "100_500",
                label: "£100 to £499",
            },
            Opt {
                v: "500_2000",
                label: "£500 to £1,999",
            },
            Opt {
                v: "2000_10000",
                label: "£2,000 to £9,999",
            },
            Opt {
                v: "gte_10000",
                label: "£10,000 or more",
            },
            Opt {
                v: "prefer_not_to_say",
                label: "Prefer not to say",
            },
        ],
        layout: "",
    },
    Question {
        id: "designer_products_per_year",
        kind: "radio",
        label: "How many products do you publish each year?",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[
            Opt {
                v: "0",
                label: "None",
            },
            Opt {
                v: "1_2",
                label: "1 to 2",
            },
            Opt {
                v: "3_5",
                label: "3 to 5",
            },
            Opt {
                v: "6_plus",
                label: "6 or more",
            },
            Opt {
                v: "prefer_not_to_say",
                label: "Prefer not to say",
            },
        ],
        layout: "grid",
    },
    Question {
        id: "designer_exclusivity",
        kind: "radio",
        label: "Would you publish exclusively through Enedi, or alongside existing marketplaces?",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[
            Opt {
                v: "exclusive",
                label: "Exclusively through Enedi",
            },
            Opt {
                v: "alongside",
                label: "Alongside existing marketplaces",
            },
            Opt {
                v: "not_sure",
                label: "Not sure",
            },
        ],
        layout: "",
    },
    Question {
        id: "h_everyone",
        kind: "heading",
        label: "For everyone",
        hint: "",
        when: When::Designer,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "existing_tools",
        kind: "checkbox",
        label: "Which tools do you use for tabletop games today?",
        hint: "Choose any.",
        when: When::Always,
        required: false,
        options: &[
            Opt {
                v: "virtual_tabletop",
                label: "A virtual tabletop (Roll20, Foundry and so on)",
            },
            Opt {
                v: "marketplace",
                label: "A content marketplace (DriveThruRPG, itch.io and so on)",
            },
            Opt {
                v: "documents",
                label: "Documents, wikis or notes apps",
            },
            Opt {
                v: "layout",
                label: "Layout software",
            },
            Opt {
                v: "paper",
                label: "Paper and pencil",
            },
            Opt {
                v: "none",
                label: "None",
            },
        ],
        layout: "",
    },
    Question {
        id: "anything_else",
        kind: "text",
        label: "Anything else you'd like to tell us?",
        hint: "",
        when: When::Always,
        required: false,
        options: &[],
        layout: "",
    },
    Question {
        id: "contact_research",
        kind: "check",
        label: "You may contact me about this research.",
        hint: "",
        when: When::Always,
        required: false,
        options: &[],
        layout: "",
    },
];

const STEPS: &[Step] = &[
    Step { id: "join", kicker: "Step 1 · Your place on the list", title: "Join the waitlist", tagline: "", lead: "Tell us where to send access and which of these you are. That saves your place.", note: "", prices: false, honeypot: true, questions: JOIN },
    Step { id: "shape", kicker: "Step 2 of 4 · Optional", title: "Help shape Enedi", tagline: PROPOSITION_TAGLINE, lead: PROPOSITION, note: "Every question is optional. “Skip the rest” sends what you have answered so far and finishes. Closing this window sends nothing more.", prices: false, honeypot: false, questions: SHAPE },
    Step { id: "pricing", kicker: "Step 3 of 4 · Optional", title: "Pricing research", tagline: "", lead: "", note: "Leave blank anything you'd rather not answer. “Not sure” and “Prefer not to say” are always fine.", prices: true, honeypot: false, questions: PRICING },
    Step { id: "background", kicker: "Step 4 of 4 · Optional", title: "A little about you", tagline: "", lead: "", note: "This helps us weight the answers. Leave out anything you'd rather not share.", prices: false, honeypot: false, questions: BACKGROUND },
];

fn roles() -> Vec<String> {
    STATE.with(|state| {
        state
            .borrow()
            .answers
            .get("roles")
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn has_role(role: &str) -> bool {
    roles().iter().any(|have| have == role)
}

fn shown(when: When) -> bool {
    match when {
        When::Always => true,
        When::Player => has_role("player"),
        When::Gm => has_role("gm"),
        When::Designer => has_role("designer"),
        When::Sells => {
            has_role("designer")
                || (has_role("gm")
                    && matches!(
                        STATE
                            .with(|state| {
                                state
                                    .borrow()
                                    .answers
                                    .get("gm_sell")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string()
                            })
                            .as_str(),
                        "yes" | "maybe"
                    ))
        }
    }
}

fn step_index() -> usize {
    let current = STATE.with(|state| state.borrow().current.clone());
    STEPS
        .iter()
        .position(|step| step.id == current)
        .unwrap_or(0)
}

fn persist() {
    STATE.with(|state| {
        let state = state.borrow();
        let saved = json!({
            "answers": state.answers,
            "current": state.current,
            "phase": state.phase,
            "signup": state.signup,
            "research": state.research,
            "via": state.via,
            "seen": state.seen,
        });
        bind::session_set(PROGRESS_KEY, &saved.to_string());
    });
}

fn restore() {
    let Some(raw) = bind::session_get(PROGRESS_KEY) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(answers) = saved.get("answers").and_then(|v| v.as_object()) {
            state.answers = answers.clone();
        }
        if let Some(phase) = saved.get("phase").and_then(|v| v.as_str()) {
            if ["signup", "invite", "research", "done"].contains(&phase) {
                state.phase = phase.to_string();
            }
        }
        if let Some(current) = saved.get("current").and_then(|v| v.as_str()) {
            if STEPS.iter().any(|step| step.id == current) {
                state.current = current.to_string();
            }
        }
        state.signup = saved
            .get("signup")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .into();
        state.research = saved
            .get("research")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .into();
        state.via = saved
            .get("via")
            .and_then(|v| v.as_str())
            .unwrap_or("signup")
            .into();
        if let Some(seen) = saved.get("seen").and_then(|v| v.as_array()) {
            state.seen = seen
                .iter()
                .filter_map(|row| row.as_str().map(str::to_string))
                .collect();
        }
        if state.phase == "research" && state.current == "join" {
            state.current = "shape".into();
        }
        if state.phase == "signup" || state.phase.is_empty() {
            state.current = "join".into();
            if state.phase.is_empty() {
                state.phase = "signup".into();
            }
        }
    });
}

fn respondent_id() -> String {
    use crate::commands::CommandStore;
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.respondent.is_empty() {
            if let Some(saved) = bind::session_get("enedi.waitlist.respondent.v1") {
                state.respondent = saved;
            }
        }
        if state.respondent.is_empty() {
            state.respondent = bind::BrowserStore.mint();
            bind::session_set("enedi.waitlist.respondent.v1", &state.respondent);
        }
        state.respondent.clone()
    })
}

pub fn start() {
    if by_id("waitlist").is_none() {
        return;
    }
    restore();
    if STATE.with(|state| state.borrow().phase.is_empty()) {
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.phase = "signup".into();
            state.current = "join".into();
            state.via = "signup".into();
        });
    }
    for trigger in query_all("[data-waitlist]") {
        let handler = Closure::wrap(Box::new(move |event: Event| {
            event.prevent_default();
            open();
        }) as Box<dyn FnMut(Event)>);
        let _ = trigger.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(close) = bind::document()
        .query_selector("[data-wl-close]")
        .ok()
        .flatten()
    {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            bind::close_dialog("waitlist");
        }) as Box<dyn FnMut(Event)>);
        let _ = close.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(form) = by_id("wl-form") {
        let handler = Closure::wrap(Box::new(move |event: Event| {
            event.prevent_default();
            submit();
        }) as Box<dyn FnMut(Event)>);
        let _ = form.add_event_listener_with_callback("submit", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    bind_nav();
}

fn bind_nav() {
    if let Some(back) = by_id("wl-back") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            collect();
            go(-1);
        }) as Box<dyn FnMut(Event)>);
        let _ = back.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(skip) = by_id("wl-skip") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            collect();
            go(1);
        }) as Box<dyn FnMut(Event)>);
        let _ = skip.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(rest) = by_id("wl-rest") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            collect();
            finish_research("skip_rest");
        }) as Box<dyn FnMut(Event)>);
        let _ = rest.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(body) = by_id("wl-body") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            collect();
            sync_visibility();
        }) as Box<dyn FnMut(Event)>);
        let _ = body.add_event_listener_with_callback("input", handler.as_ref().unchecked_ref());
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            collect();
            sync_visibility();
        }) as Box<dyn FnMut(Event)>);
        let _ = body.add_event_listener_with_callback("change", handler.as_ref().unchecked_ref());
        handler.forget();
        let click = Closure::wrap(Box::new(move |event: Event| {
            let Some(target) = event
                .target()
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
            else {
                return;
            };
            let button = target
                .closest("button, a")
                .ok()
                .flatten()
                .unwrap_or_else(|| target.clone().into());
            match button.id().as_str() {
                "wl-research" | "wl-resume" => {
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        state.phase = "research".into();
                        state.research.clear();
                        state.current = "shape".into();
                    });
                    persist();
                    render_step();
                }
                "wl-decline" => {
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        state.research = "skipped".into();
                        state.phase = "done".into();
                    });
                    persist();
                    render_done();
                }
                "wl-edit-signup" => {
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        state.phase = "signup".into();
                        state.current = "join".into();
                    });
                    persist();
                    render_step();
                }
                "wl-edit-research" => {
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        state.phase = "research".into();
                        state.research.clear();
                        state.current = "background".into();
                    });
                    persist();
                    render_step();
                }
                "wl-film" => {
                    bind::close_dialog("waitlist");
                    if let Some(trigger) = bind::document()
                        .query_selector("#begin [data-film]")
                        .ok()
                        .flatten()
                    {
                        if let Ok(el) = trigger.dyn_into::<HtmlElement>() {
                            el.click();
                        }
                    }
                }
                "wl-copy" => copy_answers(),
                "wl-download" => download_answers(),
                _ => {}
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = body.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
}

fn open() {
    bind::show_dialog("waitlist");
    match open_view(&STATE.with(|state| state.borrow().phase.clone())) {
        "invite" => render_invite(),
        "research" => render_step(),
        "done" => render_done(),
        _ => render_step(),
    }
}

fn render_step() {
    let index = step_index();
    let step = &STEPS[index];
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if !state.seen.iter().any(|id| id == step.id) {
            state.seen.push(step.id.to_string());
        }
    });
    persist();
    let mut html = format!(
        "<p class=\"wl-kicker\">{}</p><h3 class=\"wl-title\" id=\"wl-step-title\" tabindex=\"-1\">{}</h3>",
        esc(step.kicker),
        esc(step.title)
    );
    if !step.tagline.is_empty() {
        html.push_str(&format!(
            "<p class=\"wl-tagline\">{}</p>",
            esc(step.tagline)
        ));
    }
    if !step.lead.is_empty() {
        html.push_str(&format!("<p class=\"wl-lead\">{}</p>", esc(step.lead)));
    }
    if !step.note.is_empty() {
        html.push_str(&format!("<p class=\"wl-note\">{}</p>", esc(step.note)));
    }
    if step.prices {
        html.push_str(&format!(
            "<p class=\"wl-price-note\">{}</p>",
            esc(PRICE_NOTE)
        ));
    }
    for question in step.questions {
        html.push_str(&question_html(question));
    }
    if step.honeypot {
        html.push_str("<div class=\"wl-hp\" aria-hidden=\"true\"><label>Leave this field empty<input type=\"text\" name=\"company_website\" tabindex=\"-1\" autocomplete=\"off\"></label></div>");
    }
    set_html("wl-body", &html);
    restore_answers(step);
    update_chrome();
}

fn question_html(question: &Question) -> String {
    let hidden = if shown(question.when) { "" } else { " hidden" };
    let hint = if question.hint.is_empty() {
        String::new()
    } else {
        format!("<p class=\"wl-hint\">{}</p>", esc(question.hint))
    };
    let err = format!(
        "<p class=\"wl-err\" id=\"wl-{}-err\" hidden></p>",
        question.id
    );
    match question.kind {
        "info" => format!("<p class=\"wl-info wl-q\" data-q-wrap=\"{}\"{hidden}>{}</p>", question.id, esc(question.label)),
        "heading" => format!("<h4 class=\"wl-group wl-q\" data-q-wrap=\"{}\"{hidden}>{}</h4>", question.id, esc(question.label)),
        "privacy" => format!(
            "<p class=\"wl-privacy wl-q\" data-q-wrap=\"{}\"{hidden}>{} {}</p>",
            question.id,
            esc(PRIVACY_TEXT),
            esc(PRIVACY_PENDING)
        ),
        "email" => format!(
            "<div class=\"wl-q\" data-q-wrap=\"{}\"{hidden}><label class=\"wl-label\" for=\"wl-email\">{}</label>{hint}<input type=\"email\" id=\"wl-email\" name=\"email\" data-q=\"email\" autocomplete=\"email\" maxlength=\"254\">{err}</div>",
            question.id,
            esc(question.label)
        ),
        "text" => format!(
            "<div class=\"wl-q\" data-q-wrap=\"{}\"{hidden}><label class=\"wl-label\" for=\"wl-{}\">{}</label>{hint}<textarea id=\"wl-{}\" name=\"{}\" data-q=\"{}\" rows=\"3\" maxlength=\"1000\"></textarea>{err}</div>",
            question.id, question.id, esc(question.label), question.id, question.id, question.id
        ),
        "check" => format!(
            "<div class=\"wl-q\" data-q-wrap=\"{}\"{hidden}><label class=\"wl-opt\"><input type=\"checkbox\" name=\"{}\" id=\"wl-{}\" data-q=\"{}\"><span class=\"wl-opt-text\">{}</span></label>{hint}{err}</div>",
            question.id, question.id, question.id, question.id, esc(question.label)
        ),
        "select" => {
            let options = question
                .options
                .iter()
                .map(|opt| format!("<option value=\"{}\">{}</option>", esc(opt.v), esc(opt.label)))
                .collect::<String>();
            format!(
                "<div class=\"wl-q\" data-q-wrap=\"{}\"{hidden}><label class=\"wl-label\" for=\"wl-{}\">{}</label>{hint}<select id=\"wl-{}\" name=\"{}\" data-q=\"{}\"><option value=\"\">Choose one (optional)</option>{options}</select>{err}</div>",
                question.id, question.id, esc(question.label), question.id, question.id, question.id
            )
        }
        "plans" => {
            let cards = [
                ("studio", "Studio", "£9.99", "25%", "£177.51"),
                ("studio_pro", "Studio Pro", "£24.99", "15%", "£187.51"),
                ("publisher", "Publisher", "£49.99", "8%", "£180.01"),
            ]
            .into_iter()
            .map(|(id, name, price, commission, earn)| {
                format!(
                    "<label class=\"wl-plan\" data-plan=\"{id}\"><input type=\"radio\" name=\"pricing_plan\" value=\"{id}\" data-q=\"pricing_plan\"><span class=\"wl-plan-body\"><span class=\"wl-plan-name\">{name}</span><span class=\"wl-plan-row\"><span>Monthly price</span><b>{price}</b></span><span class=\"wl-plan-row\"><span>Commission</span><b>{commission}</b></span><span class=\"wl-plan-row wl-plan-earn\"><span>Your monthly earnings</span><b>{earn}</b></span></span></label>"
                )
            })
            .collect::<String>();
            let extras = question
                .options
                .iter()
                .map(|opt| {
                    format!(
                        "<label class=\"wl-opt\" data-opt=\"{}\"><input type=\"radio\" name=\"pricing_plan\" value=\"{}\" data-q=\"pricing_plan\"><span class=\"wl-opt-text\">{}</span></label>",
                        esc(opt.v), esc(opt.v), esc(opt.label)
                    )
                })
                .collect::<String>();
            format!(
                "<fieldset class=\"wl-q wl-plans-q\" data-q-wrap=\"{}\"{hidden}><legend>{}</legend>{hint}<div class=\"wl-plans\">{cards}</div><div class=\"wl-opts wl-extras\">{extras}</div>{err}</fieldset>",
                question.id,
                esc(question.label)
            )
        }
        "radio" | "checkbox" => {
            let multi = question.kind == "checkbox";
            let options = question
                .options
                .iter()
                .map(|opt| {
                    format!(
                        "<label class=\"wl-opt\" data-opt=\"{}\"><input type=\"{}\" name=\"{}\" value=\"{}\" data-q=\"{}\"><span class=\"wl-opt-text\">{}</span></label>",
                        esc(opt.v),
                        if multi { "checkbox" } else { "radio" },
                        question.id,
                        esc(opt.v),
                        question.id,
                        esc(opt.label)
                    )
                })
                .collect::<String>();
            format!(
                "<fieldset class=\"wl-q\" data-q-wrap=\"{}\"{hidden}><legend>{}</legend>{hint}<div class=\"wl-opts{}\">{options}</div>{err}</fieldset>",
                question.id,
                esc(question.label),
                if question.layout == "grid" { " is-grid" } else { "" }
            )
        }
        _ => String::new(),
    }
}

fn restore_answers(step: &Step) {
    STATE.with(|state| {
        let answers = state.borrow().answers.clone();
        for question in step.questions {
            let Some(value) = answers.get(question.id) else {
                continue;
            };
            match question.kind {
                "checkbox" => {
                    if let Some(rows) = value.as_array() {
                        for row in rows {
                            if let Some(v) = row.as_str() {
                                if let Some(input) = bind::document()
                                    .query_selector(&format!(
                                        "input[name=\"{}\"][value=\"{}\"]",
                                        question.id, v
                                    ))
                                    .ok()
                                    .flatten()
                                {
                                    bind::set_control(&input, "true");
                                }
                            }
                        }
                    }
                }
                "check" => {
                    if value.as_bool() == Some(true) {
                        if let Some(input) = by_id(&format!("wl-{}", question.id)) {
                            bind::set_control(&input, "true");
                        }
                    }
                }
                "radio" | "plans" => {
                    if let Some(v) = value.as_str() {
                        if let Some(input) = bind::document()
                            .query_selector(&format!(
                                "input[name=\"{}\"][value=\"{}\"]",
                                question.id, v
                            ))
                            .ok()
                            .flatten()
                        {
                            bind::set_control(&input, "true");
                        }
                    }
                }
                _ => {
                    if let Some(el) = by_id(&format!("wl-{}", question.id)).or_else(|| {
                        bind::document()
                            .query_selector(&format!("[name=\"{}\"]", question.id))
                            .ok()
                            .flatten()
                    }) {
                        bind::set_control(&el, value.as_str().unwrap_or(""));
                    }
                }
            }
        }
    });
}

fn collect() {
    let index = step_index();
    let step = &STEPS[index];
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        for question in step.questions {
            match question.kind {
                "info" | "heading" | "privacy" => {}
                "checkbox" => {
                    let mut values = Vec::new();
                    for input in query_all(&format!("input[name=\"{}\"]:checked", question.id)) {
                        if let Ok(box_el) = input.dyn_into::<web_sys::HtmlInputElement>() {
                            values.push(json!(box_el.value()));
                        }
                    }
                    state.answers.insert(question.id.into(), json!(values));
                }
                "check" => {
                    let on = by_id(&format!("wl-{}", question.id))
                        .map(|el| bind::checked(&el))
                        .unwrap_or(false);
                    state.answers.insert(question.id.into(), json!(on));
                }
                "radio" | "plans" => {
                    let picked = bind::document()
                        .query_selector(&format!("input[name=\"{}\"]:checked", question.id))
                        .ok()
                        .flatten()
                        .and_then(|el| el.dyn_into::<web_sys::HtmlInputElement>().ok())
                        .map(|el| el.value())
                        .unwrap_or_default();
                    state.answers.insert(question.id.into(), json!(picked));
                }
                _ => {
                    let value = by_id(&format!("wl-{}", question.id))
                        .map(|el| bind::control_value(&el))
                        .unwrap_or_default();
                    state.answers.insert(question.id.into(), json!(value));
                }
            }
        }
    });
    persist();
}

fn sync_visibility() {
    let step = &STEPS[step_index()];
    for question in step.questions {
        if let Some(el) = bind::document()
            .query_selector(&format!("[data-q-wrap=\"{}\"]", question.id))
            .ok()
            .flatten()
        {
            if shown(question.when) {
                let _ = el.remove_attribute("hidden");
            } else {
                let _ = el.set_attribute("hidden", "");
            }
        }
    }
}

fn update_chrome() {
    let (phase, signup) = STATE.with(|state| {
        let state = state.borrow();
        (state.phase.clone(), state.signup.clone())
    });
    let index = step_index();
    let last = index + 1 == STEPS.len();
    if phase == "done" {
        set_text(
            "wl-progress",
            if signup == "preview" {
                "Finished, not sent"
            } else {
                "Finished"
            },
        );
    } else if phase == "invite" {
        set_text(
            "wl-progress",
            if signup == "preview" {
                "Step 1 of 4 · not sent"
            } else {
                "Step 1 of 4 · done, you're on the list"
            },
        );
    } else if phase == "signup" {
        set_text("wl-progress", "Step 1 of 4 · Join the waitlist");
    } else {
        set_text(
            "wl-progress",
            &format!("Step {} of 4 · optional", index + 1),
        );
    }
    if let Some(bar) = by_id("wl-bar-fill") {
        let width = if phase == "done" {
            100
        } else {
            ((index + 1) * 100) / STEPS.len()
        };
        if let Ok(el) = bar.dyn_into::<HtmlElement>() {
            let _ = el.style().set_property("width", &format!("{width}%"));
        }
    }
    let in_steps = phase == "signup" || phase == "research";
    if let Some(foot) = bind::document().query_selector(".wl-foot").ok().flatten() {
        if in_steps {
            let _ = foot.remove_attribute("hidden");
        } else {
            let _ = foot.set_attribute("hidden", "");
        }
    }
    set_hidden_id("wl-back", phase != "research");
    set_hidden_id("wl-skips", phase != "research");
    set_hidden_id("wl-skip", last);
    set_text(
        "wl-rest",
        if last {
            "Skip and finish"
        } else {
            "Skip the rest"
        },
    );
    let label = if phase == "signup" {
        "Join the waitlist"
    } else if last {
        "Finish"
    } else {
        "Next →"
    };
    set_text("wl-next", label);
}

fn set_hidden_id(id: &str, hidden: bool) {
    if let Some(el) = by_id(id) {
        if hidden {
            let _ = el.set_attribute("hidden", "");
        } else {
            let _ = el.remove_attribute("hidden");
        }
    }
}

fn submit() {
    collect();
    let (phase, last) = STATE.with(|state| {
        let state = state.borrow();
        (state.phase.clone(), step_index() + 1 == STEPS.len())
    });
    match submit_action(&phase, last) {
        SubmitAction::Ignore => {}
        SubmitAction::Signup => submit_signup(),
        SubmitAction::ResearchNext => go(1),
        SubmitAction::ResearchFinish => finish_research("finish"),
    }
}

fn submit_signup() {
    let email = STATE.with(|state| {
        state
            .borrow()
            .answers
            .get("email")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    });
    let roles = roles();
    let consent = STATE.with(|state| {
        state
            .borrow()
            .answers
            .get("consent_email")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    });
    if let Some(problem) = signup_problem(&email, &roles, consent) {
        set_text("wl-status", problem);
        return;
    }
    let _ = signup_payload(
        &respondent_id(),
        &email,
        &roles,
        &bind::window()
            .location()
            .pathname()
            .unwrap_or_else(|_| "/".into()),
        &js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default(),
    );
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.signup = "preview".into();
        state.phase = "invite".into();
    });
    persist();
    render_invite();
}

fn go(delta: i32) {
    let target = step_index() as i32 + delta;
    if target < 1 {
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.phase = "invite".into();
            state.current = "join".into();
        });
        persist();
        render_invite();
        return;
    }
    let index = (target as usize).min(STEPS.len() - 1);
    STATE.with(|state| state.borrow_mut().current = STEPS[index].id.to_string());
    persist();
    render_step();
}

fn finish_research(via: &str) {
    collect();
    let (email, roles, followup, seen) = STATE.with(|state| {
        let state = state.borrow();
        (
            state
                .answers
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            roles(),
            state
                .answers
                .get("contact_research")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            state.seen.clone(),
        )
    });
    let mut answers = Map::new();
    STATE.with(|state| {
        for (key, value) in &state.borrow().answers {
            if ["email", "roles", "consent_email", "contact_research"].contains(&key.as_str()) {
                continue;
            }
            let answered = match value {
                Value::Array(rows) => !rows.is_empty(),
                Value::String(text) => !text.trim().is_empty(),
                Value::Bool(flag) => *flag,
                _ => false,
            };
            if answered {
                answers.insert(key.clone(), value.clone());
            }
        }
    });
    let _ = research_payload(
        &respondent_id(),
        &email,
        &roles,
        "/",
        "",
        &answers,
        followup,
        &seen,
        via,
        &STATE.with(|state| state.borrow().current.clone()),
    );
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.via = via.to_string();
        state.research = if answers.is_empty() && !followup {
            "skipped".into()
        } else {
            "preview".into()
        };
        state.phase = "done".into();
    });
    persist();
    render_done();
}

fn preview_actions(edit_id: &str) -> String {
    format!(
        "<p class=\"wl-actions\"><button type=\"button\" class=\"btn btn-line\" id=\"wl-copy\">Copy my answers</button><button type=\"button\" class=\"btn btn-line\" id=\"wl-download\">Download answers (JSON)</button></p><div id=\"wl-copy-area\"></div><p class=\"wl-actions\"><button type=\"button\" class=\"link-go\" id=\"{edit_id}\">← Change my answers</button></p>"
    )
}

fn render_invite() {
    let html = format!(
        "<p class=\"wl-kicker\">Preview only</p><h3 class=\"wl-title\" id=\"wl-step-title\" tabindex=\"-1\">Sign-ups aren't connected yet in this preview</h3><p class=\"wl-lead\">Nothing was sent and nothing was stored. Your sign-up is only in this page. Copy or download it so it isn't lost.</p>{}<div class=\"wl-invite\"><h4 class=\"wl-group\">Help shape Enedi (about 3 minutes, optional)</h4><p>Three short steps: what you'd use Enedi for, some pricing research, and a little background. Skip anything you like.</p><p class=\"wl-actions\"><button type=\"button\" class=\"btn btn-primary\" id=\"wl-research\">Help shape Enedi →</button><button type=\"button\" class=\"btn btn-line\" id=\"wl-decline\">No thanks, I'm done</button></p></div>",
        preview_actions("wl-edit-signup")
    );
    set_html("wl-body", &html);
    set_text("wl-status", "");
    update_chrome();
}

fn render_done() {
    let html = format!(
        "<p class=\"wl-kicker\">Preview only</p><h3 class=\"wl-title\" id=\"wl-step-title\" tabindex=\"-1\">Finished, but nothing was sent</h3><p class=\"wl-lead\">Sign-ups aren't connected yet in this preview. Nothing was sent and nothing was stored. Your answers are only in this page. Copy or download them so they aren't lost.</p>{}<p class=\"wl-links\"><a class=\"link-go\" href=\"slipway-starter.yaml\" download>Download the Slipway starter ↓</a> <button type=\"button\" class=\"link-go\" id=\"wl-film\">Watch the walkthrough →</button></p>",
        preview_actions("wl-edit-research")
    );
    set_html("wl-body", &html);
    set_text("wl-status", "");
    update_chrome();
}

fn answers_json() -> String {
    let (email, roles) = STATE.with(|state| {
        let state = state.borrow();
        (
            state
                .answers
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            roles(),
        )
    });
    let research = STATE.with(|state| state.borrow().research == "preview");
    if research {
        let mut answers = Map::new();
        STATE.with(|state| {
            answers = state.borrow().answers.clone();
        });
        research_payload(
            &respondent_id(),
            &email,
            &roles,
            "/",
            "",
            &answers,
            false,
            &STATE.with(|state| state.borrow().seen.clone()),
            "finish",
            "background",
        )
        .to_string()
    } else {
        signup_payload(&respondent_id(), &email, &roles, "/", "").to_string()
    }
}

fn copy_answers() {
    let text = answers_json();
    let clipboard = bind::window().navigator().clipboard();
    let _ = clipboard.write_text(&text);
    set_text("wl-status", "Answers copied to the clipboard.");
}

fn download_answers() {
    set_text(
        "wl-status",
        "Answers downloaded as enedi-waitlist-answers.json.",
    );
    let _ = CONSENT_ID;
}
