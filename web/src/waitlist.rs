//! Waitlist validation and payload shape. The dialog markup stays in the page.

use serde_json::{json, Map, Value};

pub const SCHEMA_VERSION: u32 = 2;
pub const CONSENT_ID: &str = "email-access-v2";

pub fn email_ok(email: &str) -> bool {
    let email = email.trim();
    if email.is_empty() || email.len() > 254 {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !local.contains(char::is_whitespace)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains(char::is_whitespace)
}

pub fn signup_problem(email: &str, roles: &[String], consent: bool) -> Option<&'static str> {
    if email.trim().is_empty() {
        return Some("Enter your email address.");
    }
    if !email_ok(email) {
        return Some("Enter a valid email address, like name@example.com.");
    }
    if roles.is_empty() {
        return Some("Choose at least one.");
    }
    if !consent {
        return Some("Tick the box so we know we may email you.");
    }
    None
}

pub fn signup_payload(
    respondent_id: &str,
    email: &str,
    roles: &[String],
    page: &str,
    submitted_at: &str,
) -> Value {
    json!({
        "schema": SCHEMA_VERSION,
        "stage": "signup",
        "respondent_id": respondent_id,
        "submitted_at": submitted_at,
        "page": page,
        "roles": roles,
        "answers": {},
        "pricing_experiment": { "shown": false, "variant_id": null },
        "contact": {
            "email": email.trim(),
            "research_followup": false,
            "consent": CONSENT_ID
        },
        "progress": {
            "steps_total": 4,
            "last_step": "join",
            "steps_seen": ["join"],
            "finished_via": "signup"
        }
    })
}

pub fn research_payload(
    respondent_id: &str,
    email: &str,
    roles: &[String],
    page: &str,
    submitted_at: &str,
    answers: &Map<String, Value>,
    followup: bool,
    seen: &[String],
    via: &str,
    last_step: &str,
) -> Value {
    json!({
        "schema": SCHEMA_VERSION,
        "stage": "research",
        "respondent_id": respondent_id,
        "submitted_at": submitted_at,
        "page": page,
        "roles": roles,
        "answers": answers,
        "pricing_experiment": { "shown": false, "variant_id": null },
        "contact": {
            "email": email.trim(),
            "research_followup": followup,
            "consent": CONSENT_ID
        },
        "progress": {
            "steps_total": 4,
            "last_step": last_step,
            "steps_seen": seen,
            "finished_via": via
        }
    })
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

pub const STEP_IDS: [&str; 4] = ["join", "shape", "pricing", "background"];

pub fn questionnaire_ids() -> &'static [&'static str] {
    &[
        "email",
        "roles",
        "consent_email",
        "use_for",
        "player_purchase_frequency",
        "player_buy_community",
        "player_create_adventures",
        "gm_sell",
        "designer_create",
        "market_categories",
        "player_price_rpg",
        "player_price_adventure",
        "player_price_campaign",
        "gm_subscribe",
        "gm_subscription_price",
        "gm_subscription_mode",
        "gm_price_artwork",
        "gm_price_music",
        "gm_price_sound_effects",
        "gm_price_scenario",
        "designer_authoring_price",
        "designer_expected_price_rpg",
        "designer_expected_price_adventure",
        "designer_higher_sub_lower_commission",
        "commission_structure",
        "commission_accepted",
        "pricing_plan",
        "designer_publishing_activity",
        "designer_monthly_revenue",
        "designer_products_per_year",
        "designer_exclusivity",
        "existing_tools",
        "anything_else",
        "contact_research",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signup_requires_email_roles_and_consent() {
        assert_eq!(
            signup_problem("", &[], false),
            Some("Enter your email address.")
        );
        assert_eq!(
            signup_problem("not-an-email", &["player".into()], true),
            Some("Enter a valid email address, like name@example.com.")
        );
        assert_eq!(
            signup_problem("ada@example.com", &[], true),
            Some("Choose at least one.")
        );
        assert_eq!(
            signup_problem("ada@example.com", &["player".into()], false),
            Some("Tick the box so we know we may email you.")
        );
        assert_eq!(
            signup_problem("ada@example.com", &["player".into()], true),
            None
        );
    }

    #[test]
    fn signup_payload_keeps_schema_2() {
        let payload = signup_payload(
            "r1",
            " ada@example.com ",
            &["player".into()],
            "/",
            "2026-12-24T00:00:00Z",
        );
        assert_eq!(payload["schema"], 2);
        assert_eq!(payload["stage"], "signup");
        assert_eq!(payload["contact"]["email"], "ada@example.com");
        assert_eq!(payload["contact"]["consent"], CONSENT_ID);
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
        assert_eq!(STEP_IDS, ["join", "shape", "pricing", "background"]);
        assert!(questionnaire_ids().contains(&"pricing_plan"));
        assert!(questionnaire_ids().contains(&"contact_research"));
        assert!(questionnaire_ids().contains(&"gm_sell"));
    }
}
