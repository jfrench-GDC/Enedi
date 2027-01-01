//! The waitlist's questions: four steps, each with a list. Edit the wording here.
//!
//! Only the first step has required questions. Everything after it may be left blank, and every
//! money question can be answered "Not sure" or "Prefer not to say".

const PROPOSITION_TAGLINE: &str = "Play for free. Create with Studio.";
const PROPOSITION: &str = "Enedi Play will be free for everyone, including local AI-powered adventures. Enedi Studio gives creators the tools to design, publish and sell their own tabletop RPGs.";

#[derive(Clone, Copy)]
pub enum When {
    Always,
    Player,
    Gm,
    Designer,
    Sells,
}

pub struct Opt {
    pub v: &'static str,
    pub label: &'static str,
}

pub struct Question {
    pub id: &'static str,
    pub kind: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub when: When,
    pub required: bool,
    pub options: &'static [Opt],
    pub layout: &'static str,
}

pub struct Step {
    pub id: &'static str,
    pub kicker: &'static str,
    pub title: &'static str,
    pub tagline: &'static str,
    pub lead: &'static str,
    pub note: &'static str,
    pub prices: bool,
    pub honeypot: bool,
    pub questions: &'static [Question],
}

pub const ROLES: &[Opt] = &[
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
/// What a seller would ask: the same prices without "I wouldn't buy this".
const PRICE_SELL_ADV: &[Opt] = PRICE_ADV.split_at(1).1;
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
    Question { id: "designer_expected_price_adventure", kind: "select", label: "What price would you expect to charge for an adventure?", hint: "", when: When::Designer, required: false, options: PRICE_SELL_ADV, layout: "" },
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

pub const STEPS: &[Step] = &[
    Step { id: "join", kicker: "Step 1 · Your place on the list", title: "Join the waitlist", tagline: "", lead: "Tell us where to send access and which of these you are. That saves your place.", note: "", prices: false, honeypot: true, questions: JOIN },
    Step { id: "shape", kicker: "Step 2 of 4 · Optional", title: "Help shape Enedi", tagline: PROPOSITION_TAGLINE, lead: PROPOSITION, note: "Every question is optional. “Skip the rest” sends what you have answered so far and finishes. Closing this window sends nothing more.", prices: false, honeypot: false, questions: SHAPE },
    Step { id: "pricing", kicker: "Step 3 of 4 · Optional", title: "Pricing research", tagline: "", lead: "", note: "Leave blank anything you'd rather not answer. “Not sure” and “Prefer not to say” are always fine.", prices: true, honeypot: false, questions: PRICING },
    Step { id: "background", kicker: "Step 4 of 4 · Optional", title: "A little about you", tagline: "", lead: "", note: "This helps us weight the answers. Leave out anything you'd rather not share.", prices: false, honeypot: false, questions: BACKGROUND },
];
