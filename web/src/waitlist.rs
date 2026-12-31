//! What the waitlist form decides: who sees which question, what is missing, which prices are
//! shown and what is sent. The page is drawn in `waitlist_ui`; the questions are in
//! `waitlist_questions`.
//!
//! The form posts JSON at most twice for one person. `signup` goes as soon as the first step is
//! handed in, so a place on the list never depends on the research. `research` goes on Finish or
//! on Skip the rest, when at least one research question was answered. Both carry the same
//! `respondent_id`, a random id made in the browser, and a retry repeats it, so a server can treat
//! (`respondent_id`, `stage`) as one record.

use serde_json::{json, Map, Value};

use crate::waitlist_questions::{Question, When, ROLES, STEPS};

pub const SCHEMA_VERSION: u32 = 2;
/// Names the wording of the consent box in the first step.
pub const CONSENT_ID: &str = "email-access-v2";
/// "Imagine you sell £250 of content each month."
pub const MONTHLY_SALES_PENCE: i64 = 25_000;

pub type Answers = Map<String, Value>;

pub fn text<'a>(answers: &'a Answers, id: &str) -> &'a str {
    answers.get(id).and_then(Value::as_str).unwrap_or("")
}

pub fn ticked(answers: &Answers, id: &str) -> bool {
    answers.get(id).and_then(Value::as_bool).unwrap_or(false)
}

pub fn list<'a>(answers: &'a Answers, id: &str) -> Vec<&'a str> {
    answers
        .get(id)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// The chosen roles, in the order the form lists them.
pub fn roles(answers: &Answers) -> Vec<&'static str> {
    let chosen = list(answers, "roles");
    ROLES
        .iter()
        .map(|role| role.v)
        .filter(|role| chosen.contains(role))
        .collect()
}

pub fn shown(when: When, answers: &Answers) -> bool {
    let role = |name| roles(answers).contains(&name);
    match when {
        When::Always => true,
        When::Player => role("player"),
        When::Gm => role("gm"),
        When::Designer => role("designer"),
        When::Sells => {
            role("designer") || (role("gm") && matches!(text(answers, "gm_sell"), "yes" | "maybe"))
        }
    }
}

pub fn email_ok(email: &str) -> bool {
    let email = email.trim();
    if email.encode_utf16().count() > 254 || email.contains(char::is_whitespace) {
        return false;
    }
    let Some((name, domain)) = email.split_once('@') else {
        return false;
    };
    let dotted = domain
        .char_indices()
        .any(|(at, ch)| ch == '.' && at > 0 && at + 1 < domain.len());
    !name.is_empty() && !domain.contains('@') && dotted
}

/// What a required question still needs.
pub fn problem(question: &Question, answers: &Answers) -> Option<&'static str> {
    if !question.required {
        return None;
    }
    match question.kind {
        "email" => {
            let email = text(answers, question.id);
            if email.trim().is_empty() {
                Some("Enter your email address.")
            } else if !email_ok(email) {
                Some("Enter a valid email address, like name@example.com.")
            } else {
                None
            }
        }
        "check" => {
            (!ticked(answers, question.id)).then_some("Tick the box so we know we may email you.")
        }
        "checkbox" => list(answers, question.id)
            .is_empty()
            .then_some("Choose at least one."),
        _ => text(answers, question.id)
            .is_empty()
            .then_some("Choose one."),
    }
}

/// The pricing experiment. Each person who reaches the plans sees one variant, whose price and
/// commission levels move apart from the baseline, in an order drawn once.
pub struct Variant {
    pub id: &'static str,
    pub price_level: &'static str,
    pub commission_level: &'static str,
}

pub const PLANS: [(&str, &str); 3] = [
    ("studio", "Studio"),
    ("studio_pro", "Studio Pro"),
    ("publisher", "Publisher"),
];

const fn variant(
    id: &'static str,
    price_level: &'static str,
    commission_level: &'static str,
) -> Variant {
    Variant {
        id,
        price_level,
        commission_level,
    }
}

pub const VARIANTS: [Variant; 6] = [
    variant("v1-baseline", "base", "base"),
    variant("v2-price-low", "low", "base"),
    variant("v3-price-high", "high", "base"),
    variant("v4-commission-low", "base", "low"),
    variant("v5-commission-high", "base", "high"),
    variant("v6-price-high-commission-low", "high", "low"),
];

/// Monthly prices in pence, in the order of `PLANS`.
fn prices(level: &str) -> [i64; 3] {
    match level {
        "low" => [799, 1999, 3999],
        "high" => [1299, 2999, 5999],
        _ => [999, 2499, 4999],
    }
}

/// Commission on sales in per cent, in the order of `PLANS`.
fn commissions(level: &str) -> [i64; 3] {
    match level {
        "low" => [20, 12, 5],
        "high" => [30, 20, 12],
        _ => [25, 15, 8],
    }
}

pub struct Figures {
    pub id: &'static str,
    pub name: &'static str,
    pub price: i64,
    pub commission: i64,
    pub commission_pence: i64,
    pub earnings: i64,
}

pub struct Experiment {
    pub variant: &'static Variant,
    pub order: Vec<&'static str>,
}

impl Experiment {
    /// Draw a variant and an order. `pick(n)` gives a random whole number below `n`.
    pub fn draw(mut pick: impl FnMut(usize) -> usize) -> Self {
        let variant = &VARIANTS[pick(VARIANTS.len())];
        let mut order: Vec<_> = PLANS.iter().map(|plan| plan.0).collect();
        for at in (1..order.len()).rev() {
            order.swap(at, pick(at + 1));
        }
        Self { variant, order }
    }

    /// The one drawn earlier in this visit, if it still names every plan.
    pub fn read(saved: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(saved).ok()?;
        let variant = VARIANTS
            .iter()
            .find(|variant| saved["variant"] == variant.id)?;
        let order: Vec<_> = saved["order"]
            .as_array()?
            .iter()
            .filter_map(|id| PLANS.iter().map(|plan| plan.0).find(|plan| id == plan))
            .collect();
        let whole = order.len() == PLANS.len() && PLANS.iter().all(|p| order.contains(&p.0));
        whole.then_some(Self { variant, order })
    }

    pub fn save(&self) -> String {
        json!({ "variant": self.variant.id, "order": self.order }).to_string()
    }

    /// The figures on the cards, in the order they are shown.
    pub fn cards(&self) -> Vec<Figures> {
        self.order
            .iter()
            .filter_map(|id| PLANS.iter().position(|plan| plan.0 == *id))
            .map(|at| {
                let price = prices(self.variant.price_level)[at];
                let commission = commissions(self.variant.commission_level)[at];
                let commission_pence = MONTHLY_SALES_PENCE * commission / 100;
                Figures {
                    id: PLANS[at].0,
                    name: PLANS[at].1,
                    price,
                    commission,
                    commission_pence,
                    earnings: MONTHLY_SALES_PENCE - commission_pence - price,
                }
            })
            .collect()
    }
}

/// 17751 pence as "£177.51".
pub fn pounds(pence: i64) -> String {
    format!("£{}.{:02}", pence / 100, pence % 100)
}

/// Pence as a number of pounds, without ".0" on a whole one.
fn in_pounds(pence: i64) -> Value {
    if pence % 100 == 0 {
        json!(pence / 100)
    } else {
        json!(pence as f64 / 100.0)
    }
}

/// Where one document comes from and how the form was left.
pub struct Sender<'a> {
    pub respondent_id: &'a str,
    pub page: &'a str,
    pub submitted_at: &'a str,
}

pub fn signup_payload(sender: &Sender, answers: &Answers) -> Value {
    json!({
        "schema": SCHEMA_VERSION,
        "stage": "signup",
        "respondent_id": sender.respondent_id,
        "submitted_at": sender.submitted_at,
        "page": sender.page,
        "roles": roles(answers),
        "answers": {},
        "pricing_experiment": { "shown": false, "variant_id": null },
        "contact": {
            "email": text(answers, "email").trim(),
            "research_followup": false,
            "consent": CONSENT_ID
        },
        "progress": {
            "steps_total": STEPS.len(),
            "last_step": "join",
            "steps_seen": ["join"],
            "finished_via": "signup"
        }
    })
}

/// Answered research questions that this person was shown. A missing one was not answered.
pub fn research_answers(answers: &Answers) -> Answers {
    let mut out = Map::new();
    let asked = STEPS.iter().skip(1).flat_map(|step| step.questions);
    for question in asked {
        if question.id == "contact_research" || !shown(question.when, answers) {
            continue;
        }
        match answers.get(question.id) {
            Some(Value::String(text)) if !text.trim().is_empty() => {
                out.insert(question.id.into(), json!(text.trim()));
            }
            Some(Value::Array(rows)) if !rows.is_empty() => {
                out.insert(question.id.into(), json!(rows));
            }
            _ => {}
        }
    }
    out
}

pub fn has_research(answers: &Answers) -> bool {
    ticked(answers, "contact_research") || !research_answers(answers).is_empty()
}

/// The signup again, with the research answers and the prices this person was shown.
pub fn research_payload(
    sender: &Sender,
    answers: &Answers,
    seen: &[String],
    last_step: &str,
    via: &str,
    experiment: &Experiment,
) -> Value {
    let mut payload = signup_payload(sender, answers);
    payload["stage"] = json!("research");
    payload["answers"] = Value::Object(research_answers(answers));
    payload["contact"]["research_followup"] = json!(ticked(answers, "contact_research"));
    payload["progress"]["last_step"] = json!(last_step);
    payload["progress"]["steps_seen"] = json!(seen);
    payload["progress"]["finished_via"] = json!(via);
    if shown(When::Sells, answers) && seen.iter().any(|step| step == "pricing") {
        let plans: Vec<Value> = experiment
            .cards()
            .iter()
            .map(|plan| {
                json!({
                    "id": plan.id,
                    "name": plan.name,
                    "price_gbp_per_month": in_pounds(plan.price),
                    "commission_percent": plan.commission,
                    "monthly_earnings_gbp": in_pounds(plan.earnings),
                })
            })
            .collect();
        let choice = text(answers, "pricing_plan");
        payload["pricing_experiment"] = json!({
            "shown": true,
            "variant_id": experiment.variant.id,
            "price_level": experiment.variant.price_level,
            "commission_level": experiment.variant.commission_level,
            "monthly_sales_gbp": in_pounds(MONTHLY_SALES_PENCE),
            "card_order": experiment.order,
            "plans": plans,
            "choice": if choice.is_empty() { Value::Null } else { json!(choice) },
        });
    }
    payload
}

/// What opening the dialog should show. A finished or invited signup stays
/// on that screen; redrawing the email form while leaving `invite` in place
/// makes the next Join submit do nothing.
pub fn open_view(phase: &str) -> &'static str {
    match phase {
        "invite" => "invite",
        "research" => "research",
        "done" => "done",
        _ => "signup",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitAction {
    Signup,
    ResearchNext,
    ResearchFinish,
    Ignore,
}

/// Finish on an optional research step must not re-run the signup checks.
/// Those fields are gone once the questionnaire replaces the email form.
pub fn submit_action(phase: &str, last_research_step: bool) -> SubmitAction {
    match phase {
        "research" if last_research_step => SubmitAction::ResearchFinish,
        "research" => SubmitAction::ResearchNext,
        "invite" | "done" => SubmitAction::Ignore,
        _ => SubmitAction::Signup,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENDER: Sender = Sender {
        respondent_id: "r1",
        page: "/",
        submitted_at: "2026-12-24T00:00:00Z",
    };

    fn answers(value: Value) -> Answers {
        value.as_object().unwrap().clone()
    }

    fn missing(value: Value) -> Vec<&'static str> {
        let given = answers(value);
        STEPS[0]
            .questions
            .iter()
            .filter_map(|question| problem(question, &given))
            .collect()
    }

    #[test]
    fn signup_requires_email_roles_and_consent() {
        assert_eq!(
            missing(json!({})),
            [
                "Enter your email address.",
                "Choose at least one.",
                "Tick the box so we know we may email you."
            ]
        );
        assert_eq!(
            missing(json!({"email": "not-an-email", "roles": ["player"], "consent_email": true})),
            ["Enter a valid email address, like name@example.com."]
        );
        assert_eq!(
            missing(json!({"email": "ada@example.com", "consent_email": true})),
            ["Choose at least one."]
        );
        assert_eq!(
            missing(json!({"email": "ada@example.com", "roles": ["player"]})),
            ["Tick the box so we know we may email you."]
        );
        assert!(missing(
            json!({"email": "ada@example.com", "roles": ["player"], "consent_email": true})
        )
        .is_empty());
    }

    #[test]
    fn an_address_needs_one_at_sign_and_a_dot_inside_its_domain() {
        for good in ["ada@example.com", " ada@example.co.uk ", "a@b.c"] {
            assert!(email_ok(good), "{good}");
        }
        for bad in [
            "",
            "ada",
            "@example.com",
            "ada@example",
            "ada@.com",
            "ada@example.",
            "a@b@c.de",
            "a da@example.com",
        ] {
            assert!(!email_ok(bad), "{bad}");
        }
        assert!(!email_ok(&format!("{}@example.com", "a".repeat(250))));
    }

    #[test]
    fn only_the_first_step_requires_anything() {
        for step in &STEPS[1..] {
            assert!(step.questions.iter().all(|question| !question.required));
        }
    }

    #[test]
    fn signup_payload_keeps_schema_2() {
        let payload = signup_payload(
            &SENDER,
            &answers(json!({"email": " ada@example.com ", "roles": ["designer", "player"]})),
        );
        assert_eq!(payload["schema"], 2);
        assert_eq!(payload["stage"], "signup");
        assert_eq!(payload["contact"]["email"], "ada@example.com");
        assert_eq!(payload["contact"]["consent"], CONSENT_ID);
        assert_eq!(payload["roles"], json!(["player", "designer"]));
        assert_eq!(payload["answers"], json!({}));
    }

    #[test]
    fn plans_show_what_is_left_of_the_sales() {
        for variant in &VARIANTS {
            let order = PLANS.iter().map(|plan| plan.0).collect();
            for card in (Experiment { variant, order }).cards() {
                assert_eq!(
                    card.earnings + card.price + card.commission_pence,
                    MONTHLY_SALES_PENCE
                );
            }
        }
        let first = Experiment::draw(|_| 0).cards().remove(0);
        assert_eq!((first.id, first.price), ("studio_pro", 2499));
        assert_eq!(pounds(first.earnings), "£187.51");
    }

    #[test]
    fn a_drawn_experiment_stays_for_the_visit_and_a_broken_one_is_drawn_again() {
        let mut turn = 0;
        let drawn = Experiment::draw(|max| {
            turn += 1;
            turn % max
        });
        let again = Experiment::read(&drawn.save()).unwrap();
        assert_eq!(again.variant.id, drawn.variant.id);
        assert_eq!(again.order, drawn.order);
        for broken in [
            "",
            "null",
            r#"{"variant":"v1-baseline","order":["studio"]}"#,
            r#"{"variant":"gone","order":["studio","studio_pro","publisher"]}"#,
        ] {
            assert!(Experiment::read(broken).is_none(), "{broken}");
        }
    }

    #[test]
    fn research_sends_answers_to_shown_questions_and_the_prices_that_were_seen() {
        let experiment = Experiment::draw(|_| 0);
        let seen: Vec<String> = ["join", "shape", "pricing"].map(String::from).into();
        let mut given = answers(json!({
            "email": "ada@example.com",
            "roles": ["gm"],
            "consent_email": true,
            "gm_sell": "no",
            "use_for": [],
            "player_buy_community": "yes",
            "pricing_plan": "studio",
            "anything_else": "  More maps.  ",
            "contact_research": true,
        }));
        let send = |given: &Answers| {
            research_payload(&SENDER, given, &seen, "pricing", "skip_rest", &experiment)
        };
        let payload = send(&given);
        assert_eq!(
            payload["answers"],
            json!({"gm_sell": "no", "anything_else": "More maps."})
        );
        assert_eq!(payload["contact"]["research_followup"], true);
        assert_eq!(payload["pricing_experiment"]["shown"], false);
        assert_eq!(payload["progress"]["finished_via"], "skip_rest");

        given.insert("gm_sell".into(), json!("maybe"));
        let payload = send(&given);
        assert_eq!(payload["answers"]["pricing_plan"], "studio");
        let shown = &payload["pricing_experiment"];
        assert_eq!(shown["variant_id"], "v1-baseline");
        assert_eq!(shown["choice"], "studio");
        assert_eq!(shown["monthly_sales_gbp"], 250);
        assert_eq!(shown["plans"][0]["monthly_earnings_gbp"], 187.51);
    }

    #[test]
    fn signing_up_alone_is_not_research() {
        let mut given = answers(json!({"email": "ada@example.com", "roles": ["gm"]}));
        assert!(!has_research(&given));
        given.insert("existing_tools".into(), json!(["paper"]));
        assert!(has_research(&given));
    }

    #[test]
    fn reopening_keeps_the_invite_after_signup() {
        assert_eq!(open_view("invite"), "invite");
        assert_eq!(open_view("research"), "research");
        assert_eq!(open_view("done"), "done");
        assert_eq!(open_view(""), "signup");
        assert_eq!(submit_action("invite", false), SubmitAction::Ignore);
    }

    #[test]
    fn research_finish_does_not_rerun_signup_checks() {
        assert_eq!(
            submit_action("research", true),
            SubmitAction::ResearchFinish
        );
        assert_eq!(submit_action("research", false), SubmitAction::ResearchNext);
        assert_eq!(submit_action("signup", false), SubmitAction::Signup);
        assert_eq!(submit_action("", false), SubmitAction::Signup);
    }

    #[test]
    fn the_questionnaire_keeps_all_four_steps() {
        let steps: Vec<_> = STEPS.iter().map(|step| step.id).collect();
        assert_eq!(steps, ["join", "shape", "pricing", "background"]);
        let asked: Vec<_> = STEPS
            .iter()
            .flat_map(|step| step.questions)
            .map(|question| question.id)
            .collect();
        for id in ["pricing_plan", "contact_research", "gm_sell"] {
            assert!(asked.contains(&id), "{id}");
        }
    }
}
