//! Draws the waitlist dialog and listens to it. What it decides is in `waitlist`. Markup classes
//! stay in the page stylesheet.

#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;

use serde_json::{json, Map, Value};
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, HtmlInputElement};

use crate::bind::{self, by_id, flag_attr, set_attr, set_html, set_text};
use crate::html::esc;
use crate::waitlist::{self, pounds, Answers, Experiment, Sender, SubmitAction};
use crate::waitlist_questions::{Opt, Question, Step, STEPS};

const EXPERIMENT_KEY: &str = "enedi.waitlist.experiment.v1";
const RESPONDENT_KEY: &str = "enedi.waitlist.respondent.v1";
const PROGRESS_KEY: &str = "enedi.waitlist.progress.v2";
const SEND_TIMEOUT_MS: i32 = 15_000;
const PRICE_NOTE: &str =
    "Illustrative pricing for market research. Nothing is on sale and nothing here is a commitment.";
const PRIVACY_TEXT: &str = "We use your answers to shape Enedi and email you about access. You can ask us to remove your details at any time.";
/// Leave this out once there is a privacy page and a way to ask for removal.
const PRIVACY_PENDING: &str =
    "There isn't a privacy page or a removal form yet. Both will be in place before launch.";

thread_local! {
    static STATE: RefCell<Form> = RefCell::new(Form::default());
}

/// `phase` is signup (step 1), invite (signed up, offered the research), research (steps 2 to 4)
/// or done. `signup` and `research` hold how each was sent: "" (not yet), sent, preview (the page
/// has no address to send to) or skipped.
struct Form {
    answers: Answers,
    current: String,
    phase: String,
    signup: String,
    research: String,
    via: String,
    seen: Vec<String>,
    /// The field that no person sees was filled in: look finished and send nothing.
    bot: bool,
    sending: bool,
    failed: bool,
    /// Kept here too, for a browser that blocks storage.
    respondent: String,
    experiment: String,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            answers: Map::from_iter([("roles".to_string(), json!([]))]),
            current: "join".into(),
            phase: "signup".into(),
            signup: String::new(),
            research: String::new(),
            via: "signup".into(),
            seen: Vec::new(),
            bot: false,
            sending: false,
            failed: false,
            respondent: String::new(),
            experiment: String::new(),
        }
    }
}

fn read<T>(look: impl FnOnce(&Form) -> T) -> T {
    STATE.with(|state| look(&state.borrow()))
}

fn change<T>(act: impl FnOnce(&mut Form) -> T) -> T {
    STATE.with(|state| act(&mut state.borrow_mut()))
}

fn step_index() -> usize {
    read(|form| {
        STEPS
            .iter()
            .position(|step| step.id == form.current)
            .unwrap_or(0)
    })
}

fn persist() {
    let saved = read(|form| {
        json!({
            "answers": form.answers,
            "current": form.current,
            "phase": form.phase,
            "signup": form.signup,
            "research": form.research,
            "via": form.via,
            "seen": form.seen,
            "bot": form.bot,
        })
    });
    bind::session_set(PROGRESS_KEY, &saved.to_string());
}

fn restore() {
    let Some(saved) =
        bind::session_get(PROGRESS_KEY).and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    else {
        return;
    };
    let Some(answers) = saved["answers"].as_object() else {
        return;
    };
    let word = |key: &str| saved[key].as_str().unwrap_or("").to_string();
    change(|form| {
        form.answers.extend(answers.clone());
        if !form.answers["roles"].is_array() {
            form.answers.insert("roles".into(), json!([]));
        }
        if ["signup", "invite", "research", "done"].contains(&word("phase").as_str()) {
            form.phase = word("phase");
        }
        if STEPS.iter().any(|step| step.id == word("current")) {
            form.current = word("current");
        }
        form.signup = word("signup");
        form.research = word("research");
        if !word("via").is_empty() {
            form.via = word("via");
        }
        form.seen = saved["seen"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|id| STEPS.iter().any(|step| step.id == *id))
            .map(String::from)
            .collect();
        form.bot = saved["bot"] == true;
        if form.phase == "research" && form.current == "join" {
            form.current = "shape".into();
        }
        if form.phase == "signup" {
            form.current = "join".into();
        }
    });
}

/// The random id that joins this person's two documents.
fn respondent_id() -> String {
    let id = bind::session_get(RESPONDENT_KEY)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| read(|form| form.respondent.clone()));
    if !id.is_empty() {
        return id;
    }
    let id = bind::mint_id();
    change(|form| form.respondent = id.clone());
    bind::session_set(RESPONDENT_KEY, &id);
    id
}

/// The prices this person sees. Drawn once, so a reload or Back does not change them.
fn experiment() -> Experiment {
    let saved = bind::session_get(EXPERIMENT_KEY)
        .and_then(|saved| Experiment::read(&saved))
        .or_else(|| read(|form| Experiment::read(&form.experiment)));
    if let Some(saved) = saved {
        return saved;
    }
    let drawn =
        Experiment::draw(|max| ((js_sys::Math::random() * max as f64) as usize).min(max - 1));
    let saved = drawn.save();
    bind::session_set(EXPERIMENT_KEY, &saved);
    change(|form| form.experiment = saved);
    drawn
}

pub fn start() {
    let Some(body) = by_id("wl-body") else {
        return;
    };
    restore();
    for trigger in bind::query_all("[data-waitlist]") {
        bind::on(&trigger, "click", |event| {
            event.prevent_default();
            open();
        });
    }
    if let Some(close) = bind::find("#waitlist [data-wl-close]") {
        bind::on(&close, "click", |_| bind::close_dialog("waitlist"));
    }
    if let Some(form) = by_id("wl-form") {
        bind::on(&form, "submit", |event| {
            event.prevent_default();
            submit();
        });
    }
    let steps: [(&str, fn()); 3] = [
        ("wl-back", || go(-1)),
        ("wl-skip", || go(1)),
        ("wl-rest", || finish_research("skip_rest")),
    ];
    for (id, act) in steps {
        if let Some(button) = by_id(id) {
            bind::on(&button, "click", move |_| {
                if read(|form| form.phase == "research" && !form.sending) {
                    collect();
                    act();
                }
            });
        }
    }
    bind::on(&body, "input", answer_changed);
    bind::on(&body, "change", answer_changed);
    bind::on(&body, "click", pressed);
}

fn pressed(event: Event) {
    let Some(button) = bind::hit(&event, "button, a") else {
        return;
    };
    match button.id().as_str() {
        "wl-research" | "wl-resume" => turn_to("research", "shape"),
        "wl-edit-research" => turn_to("research", STEPS[STEPS.len() - 1].id),
        "wl-edit-signup" => turn_to("signup", "join"),
        "wl-decline" => {
            change(|form| {
                form.research = "skipped".into();
                form.phase = "done".into();
            });
            persist();
            render_done();
        }
        "wl-film" => {
            bind::close_dialog("waitlist");
            if let Some(film) = bind::find("#begin [data-film]") {
                film.click();
            }
        }
        "wl-copy" => copy_answers(),
        "wl-download" => download_answers(),
        _ => {}
    }
}

fn turn_to(phase: &str, step: &str) {
    change(|form| {
        form.phase = phase.into();
        form.current = step.into();
        if phase == "research" {
            form.research.clear();
        }
    });
    persist();
    render_step();
}

fn open() {
    bind::show_dialog("waitlist");
    change(|form| form.failed = false);
    match waitlist::open_view(&read(|form| form.phase.clone())) {
        "invite" => render_invite(),
        "done" => render_done(),
        _ => {
            let started = read(|form| {
                form.answers.keys().any(|key| key != "roles")
                    || !waitlist::roles(&form.answers).is_empty()
            });
            render_step();
            say(
                if started {
                    "Your earlier answers are still here."
                } else {
                    ""
                },
                false,
            );
        }
    }
}

fn say(message: &str, wrong: bool) {
    set_text("wl-status", message);
    if let Some(line) = by_id("wl-status") {
        let _ = line.class_list().toggle_with_force("is-error", wrong);
    }
}

/// Fill the dialog, from the top, and put the reader on its heading.
fn draw(html: &str) {
    set_html("wl-body", html);
    set_attr("wl-body", "aria-labelledby", "wl-step-title");
    if let Some(body) = by_id("wl-body") {
        body.set_scroll_top(0);
    }
}

fn focus_heading() {
    if let Some(heading) = bind::html_by_id("wl-step-title") {
        bind::focus_still(&heading);
    }
}

fn title(kicker: &str, title: &str) -> String {
    format!(
        "<p class=\"wl-kicker\">{}</p><h3 class=\"wl-title\" id=\"wl-step-title\" tabindex=\"-1\">{}</h3>",
        esc(kicker),
        esc(title)
    )
}

fn paragraph(class: &str, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!("<p class=\"{class}\">{}</p>", esc(text))
}

fn render_step() {
    let step = &STEPS[step_index()];
    if !read(|form| form.seen.iter().any(|id| id == step.id)) {
        change(|form| form.seen.push(step.id.into()));
        persist();
    }
    let mut html = title(step.kicker, step.title);
    html.push_str(&paragraph("wl-tagline", step.tagline));
    html.push_str(&paragraph("wl-lead", step.lead));
    html.push_str(&paragraph("wl-note", step.note));
    if step.prices {
        html.push_str(&paragraph("wl-price-note", PRICE_NOTE));
    }
    let answers = read(|form| form.answers.clone());
    for question in step.questions {
        html.push_str(&question_html(question, &answers));
    }
    if step.honeypot {
        // People never see or reach this field; a program tends to fill in every one.
        html.push_str("<div class=\"wl-hp\" aria-hidden=\"true\"><label>Leave this field empty<input type=\"text\" name=\"company_website\" tabindex=\"-1\" autocomplete=\"off\"></label></div>");
    }
    draw(&html);
    restore_answers(step, &answers);
    update_chrome();
    focus_heading();
}

fn option_html(question: &Question, opt: &Opt, kind: &str) -> String {
    let (id, value) = (question.id, esc(opt.v));
    format!(
        "<label class=\"wl-opt\" data-opt=\"{value}\"><input type=\"{kind}\" name=\"{id}\" value=\"{value}\" data-q=\"{id}\"><span class=\"wl-opt-text\">{}</span></label>",
        esc(opt.label)
    )
}

fn options_html(question: &Question, kind: &str) -> String {
    question
        .options
        .iter()
        .map(|opt| option_html(question, opt, kind))
        .collect()
}

fn plan_cards() -> String {
    experiment()
        .cards()
        .iter()
        .map(|plan| {
            format!(
                "<label class=\"wl-plan\" data-plan=\"{id}\"><input type=\"radio\" name=\"pricing_plan\" value=\"{id}\" data-q=\"pricing_plan\"><span class=\"wl-plan-body\"><span class=\"wl-plan-name\">{name}</span><span class=\"wl-plan-row\"><span>Monthly price</span><b>{price}</b></span><span class=\"wl-plan-row\"><span>Commission</span><b>{commission}%</b></span><span class=\"wl-plan-row wl-plan-earn\"><span>Your monthly earnings</span><b data-earnings=\"{id}\">{earnings}</b></span><small>{sales} sold, less {taken} commission, less {price} for the plan.</small></span></label>",
                id = plan.id,
                name = esc(plan.name),
                price = pounds(plan.price),
                commission = plan.commission,
                earnings = pounds(plan.earnings),
                sales = pounds(waitlist::MONTHLY_SALES_PENCE),
                taken = pounds(plan.commission_pence),
            )
        })
        .collect()
}

fn question_html(question: &Question, answers: &Answers) -> String {
    let id = question.id;
    let label = esc(question.label);
    let hidden = if waitlist::shown(question.when, answers) {
        ""
    } else {
        " hidden"
    };
    let wrap = format!("data-q-wrap=\"{id}\"{hidden}");
    let (hint, hint_id) = if question.hint.is_empty() {
        (String::new(), String::new())
    } else {
        (
            format!(
                "<p class=\"wl-hint\" id=\"wl-{id}-hint\">{}</p>",
                esc(question.hint)
            ),
            format!("wl-{id}-hint "),
        )
    };
    let err = format!("<p class=\"wl-err\" id=\"wl-{id}-err\" hidden></p>");
    let described = format!("aria-describedby=\"{hint_id}wl-{id}-err\"");
    let control = format!("id=\"wl-{id}\" name=\"{id}\" data-q=\"{id}\" {described}");
    let required = if question.required {
        " aria-required=\"true\""
    } else {
        ""
    };
    let field = |inner: String| {
        format!("<div class=\"wl-q\" {wrap}><label class=\"wl-label\" for=\"wl-{id}\">{label}</label>{hint}{inner}{err}</div>")
    };
    match question.kind {
        "info" => format!("<p class=\"wl-info wl-q\" {wrap}>{label}</p>"),
        "heading" => format!("<h4 class=\"wl-group wl-q\" {wrap}>{label}</h4>"),
        "privacy" => format!(
            "<p class=\"wl-privacy wl-q\" {wrap}>{} {}</p>",
            esc(PRIVACY_TEXT),
            esc(PRIVACY_PENDING)
        ),
        "email" => field(format!(
            "<input type=\"email\" {control} autocomplete=\"email\" inputmode=\"email\" maxlength=\"254\" spellcheck=\"false\"{required} value=\"{}\">",
            esc(waitlist::text(answers, id))
        )),
        "text" => field(format!(
            "<textarea {control} rows=\"3\" maxlength=\"1000\"></textarea>"
        )),
        "select" => {
            let options: String = question
                .options
                .iter()
                .map(|opt| format!("<option value=\"{}\">{}</option>", esc(opt.v), esc(opt.label)))
                .collect();
            field(format!(
                "<select {control}><option value=\"\">Choose one (optional)</option>{options}</select>"
            ))
        }
        "check" => format!(
            "<div class=\"wl-q\" {wrap}><label class=\"wl-opt\"><input type=\"checkbox\" {control}{required}><span class=\"wl-opt-text\">{label}</span></label>{hint}{err}</div>"
        ),
        "plans" => format!(
            "<fieldset class=\"wl-plans-q wl-q\" {wrap} {described}><legend>{label}</legend>{hint}<div class=\"wl-plans\">{}</div><div class=\"wl-opts wl-extras\">{}</div>{err}</fieldset>",
            plan_cards(),
            options_html(question, "radio")
        ),
        kind => format!(
            "<fieldset class=\"wl-q\" {wrap} {described}><legend>{label}</legend>{hint}<div class=\"wl-opts{}\">{}</div>{err}</fieldset>",
            if question.layout == "grid" { " is-grid" } else { "" },
            options_html(question, kind)
        ),
    }
}

/// The question's controls: one, or one for each option.
fn inputs(question: &Question) -> Vec<HtmlElement> {
    bind::all(&format!("#wl-form [name=\"{}\"]", question.id))
}

fn as_input(el: &HtmlElement) -> Option<&HtmlInputElement> {
    el.dyn_ref()
}

fn restore_answers(step: &Step, answers: &Answers) {
    for question in step.questions {
        let Some(value) = answers.get(question.id) else {
            continue;
        };
        for control in inputs(question) {
            match (question.kind, as_input(&control)) {
                ("checkbox", Some(input)) => input
                    .set_checked(waitlist::list(answers, question.id).contains(&&*input.value())),
                ("check", Some(input)) => input.set_checked(value == true),
                ("radio" | "plans", Some(input)) => input.set_checked(*value == *input.value()),
                _ => bind::set_control(&control, value.as_str().unwrap_or("")),
            }
        }
    }
}

/// What the page holds for a question now, or nothing if the question takes no answer.
fn read_answer(question: &Question) -> Option<Value> {
    let controls = inputs(question);
    let picked = || {
        controls
            .iter()
            .filter_map(as_input)
            .filter(|input| input.checked())
            .map(HtmlInputElement::value)
    };
    let first = controls.first()?;
    Some(match question.kind {
        "checkbox" => json!(picked().collect::<Vec<_>>()),
        "check" => json!(bind::checked(first)),
        "radio" | "plans" => json!(picked().next().unwrap_or_default()),
        _ => json!(bind::control_value(first)),
    })
}

/// Take in the whole step. A browser that fills in a form may not report each field.
fn collect() {
    for question in STEPS[step_index()].questions {
        if let Some(value) = read_answer(question) {
            change(|form| form.answers.insert(question.id.into(), value));
        }
    }
    persist();
}

fn answer_changed(event: Event) {
    let Some(control) = bind::hit(&event, "[data-q]") else {
        return;
    };
    let id = control.get_attribute("data-q").unwrap_or_default();
    let step = &STEPS[step_index()];
    let Some(question) = step.questions.iter().find(|question| question.id == id) else {
        return;
    };
    let Some(value) = read_answer(question) else {
        return;
    };
    change(|form| {
        form.answers.insert(id.clone(), value);
        form.failed = false;
    });
    mark(question, None);
    let answers = read(|form| form.answers.clone());
    for question in step.questions {
        if let Some(wrap) = wrap_of(question) {
            flag_attr(&wrap, "hidden", !waitlist::shown(question.when, &answers));
        }
    }
    persist();
    update_chrome();
    say("", false);
}

fn wrap_of(question: &Question) -> Option<HtmlElement> {
    bind::find(&format!("#wl-body [data-q-wrap=\"{}\"]", question.id))
}

/// Show or take away what is wrong with an answer.
fn mark(question: &Question, message: Option<&str>) {
    let Some(wrap) = wrap_of(question) else {
        return;
    };
    let _ = wrap
        .class_list()
        .toggle_with_force("is-invalid", message.is_some());
    if let Some(err) = bind::find_in(&wrap, ".wl-err") {
        err.set_text_content(Some(message.unwrap_or("")));
        flag_attr(&err, "hidden", message.is_none());
    }
    // A group of boxes has no single control to blame.
    if question.kind == "checkbox" {
        return;
    }
    if let Some(control) = inputs(question).first() {
        if message.is_some() {
            let _ = control.set_attribute("aria-invalid", "true");
        } else {
            let _ = control.remove_attribute("aria-invalid");
        }
    }
}

/// Point out every missing answer and go to the first.
fn step_is_complete() -> bool {
    let answers = read(|form| form.answers.clone());
    let wrong: Vec<_> = STEPS[step_index()]
        .questions
        .iter()
        .filter(|question| waitlist::shown(question.when, &answers))
        .filter_map(|question| Some((question, waitlist::problem(question, &answers)?)))
        .collect();
    for (question, message) in &wrong {
        mark(question, Some(message));
    }
    let Some((first, _)) = wrong.first() else {
        return true;
    };
    if let Some(control) = inputs(first).first() {
        bind::focus_still(control);
    }
    if let Some(wrap) = wrap_of(first) {
        let options = web_sys::ScrollIntoViewOptions::new();
        options.set_block(web_sys::ScrollLogicalPosition::Nearest);
        wrap.scroll_into_view_with_scroll_into_view_options(&options);
    }
    say(
        &if wrong.len() == 1 {
            "One answer is needed before you continue.".to_string()
        } else {
            format!("{} answers are needed before you continue.", wrong.len())
        },
        true,
    );
    false
}

/// The progress line, the bar and the buttons.
fn update_chrome() {
    let index = step_index();
    let last = index + 1 == STEPS.len();
    let (phase, preview, sending, failed) = read(|form| {
        (
            form.phase.clone(),
            form.signup == "preview",
            form.sending,
            form.failed,
        )
    });
    let optional = format!("Step {} of {} · optional", index + 1, STEPS.len());
    let (progress, reached) = match (phase.as_str(), preview) {
        ("done", true) => ("Finished, not sent", STEPS.len()),
        ("done", false) => ("Finished", STEPS.len()),
        ("invite", true) => ("Step 1 of 4 · not sent", 1),
        ("invite", false) => ("Step 1 of 4 · done, you're on the list", 1),
        ("signup", _) => ("Step 1 of 4 · Join the waitlist", 1),
        _ => (optional.as_str(), index + 1),
    };
    set_text("wl-progress", progress);
    if let Some(bar) = bind::html_by_id("wl-bar-fill") {
        bind::style(&bar, "width", &format!("{}%", reached * 100 / STEPS.len()));
    }
    let research = phase == "research";
    if let Some(foot) = bind::find("#wl-form .wl-foot") {
        flag_attr(&foot, "hidden", !research && phase != "signup");
    }
    bind::show("wl-back", research);
    bind::show("wl-skips", research);
    bind::show("wl-skip", !last);
    set_text(
        "wl-rest",
        if last {
            "Skip and finish"
        } else {
            "Skip the rest"
        },
    );
    set_text(
        "wl-next",
        match phase.as_str() {
            _ if sending => "Sending…",
            "signup" if failed => "Try again",
            "signup" => "Join the waitlist",
            _ if last && failed => "Try again",
            _ if last => "Finish",
            _ => "Next →",
        },
    );
    for id in ["wl-next", "wl-back", "wl-skip", "wl-rest"] {
        if let Some(button) = by_id(id) {
            flag_attr(&button, "disabled", sending);
        }
    }
    set_attr("wl-next", "aria-busy", bind::yes(sending));
}

fn go(delta: i32) {
    change(|form| form.failed = false);
    say("", false);
    let target = step_index() as i32 + delta;
    if target < 1 {
        // The signup is done, so Back from the first optional step shows the invitation again.
        change(|form| {
            form.phase = "invite".into();
            form.current = "join".into();
        });
        persist();
        render_invite();
        return;
    }
    let index = (target as usize).min(STEPS.len() - 1);
    change(|form| form.current = STEPS[index].id.into());
    persist();
    render_step();
}

fn submit() {
    let action = waitlist::submit_action(
        &read(|form| form.phase.clone()),
        step_index() + 1 == STEPS.len(),
    );
    if action == SubmitAction::Ignore || read(|form| form.sending) {
        return;
    }
    collect();
    if !step_is_complete() {
        return;
    }
    match action {
        SubmitAction::Ignore => {}
        SubmitAction::Signup => submit_signup(),
        SubmitAction::ResearchNext => go(1),
        SubmitAction::ResearchFinish => finish_research("finish"),
    }
}

fn submit_signup() {
    let filled = bind::find("#wl-form [name=\"company_website\"]")
        .is_some_and(|field| !bind::control_value(&field).is_empty());
    if filled {
        change(|form| form.bot = true);
    }
    send("signup", |outcome| {
        change(|form| {
            form.signup = outcome.into();
            form.phase = "invite".into();
        });
        persist();
        if dialog_open() {
            render_invite();
        }
    });
}

fn finish_research(via: &str) {
    change(|form| form.via = via.into());
    let done = |outcome: &str| {
        change(|form| {
            form.research = outcome.into();
            form.phase = "done".into();
        });
        persist();
        if dialog_open() {
            render_done();
        }
    };
    if read(|form| waitlist::has_research(&form.answers)) {
        send("research", done);
    } else {
        done("skipped");
    }
}

fn dialog_open() -> bool {
    by_id("waitlist").is_some_and(|dialog| dialog.has_attribute("open"))
}

fn payload(stage: &str) -> Value {
    let respondent = respondent_id();
    let page = bind::window().location().pathname().unwrap_or_default();
    let now = String::from(js_sys::Date::new_0().to_iso_string());
    let sender = Sender {
        respondent_id: &respondent,
        page: &page,
        submitted_at: &now,
    };
    if stage == "signup" {
        return read(|form| waitlist::signup_payload(&sender, &form.answers));
    }
    let experiment = experiment();
    read(|form| {
        waitlist::research_payload(
            &sender,
            &form.answers,
            &form.seen,
            &form.current,
            &form.via,
            &experiment,
        )
    })
}

/// Post one document to the address in the form's `data-endpoint`. `done` hears "sent", or
/// "preview" while the page has no address. After a failure everything stays as it was typed.
fn send(stage: &'static str, done: impl FnOnce(&str) + 'static) {
    let endpoint = by_id("wl-form")
        .and_then(|form| form.get_attribute("data-endpoint"))
        .unwrap_or_default();
    if read(|form| form.bot) {
        return done("sent");
    }
    if endpoint.is_empty() {
        return done("preview");
    }
    change(|form| {
        form.sending = true;
        form.failed = false;
    });
    say("Sending…", false);
    update_chrome();
    let body = payload(stage).to_string();
    bind::post_json(&endpoint, &body, SEND_TIMEOUT_MS, move |answer| {
        change(|form| form.sending = false);
        let Err(failure) = answer else {
            return done("sent");
        };
        change(|form| form.failed = true);
        if !dialog_open() {
            return;
        }
        let what = if stage == "signup" {
            "We couldn't save your place"
        } else {
            "We couldn't send your answers"
        };
        let why = if failure == "AbortError" {
            " (it took too long)"
        } else {
            ""
        };
        say(&format!("{what}{why}. Everything you typed is still here. Check your connection and try again."), true);
        update_chrome();
        if let Some(next) = bind::html_by_id("wl-next") {
            let _ = next.focus();
        }
    });
}

fn preview_actions(edit_id: &str) -> String {
    format!(
        "<p class=\"wl-actions\"><button type=\"button\" class=\"btn btn-line\" id=\"wl-copy\">Copy my answers</button><button type=\"button\" class=\"btn btn-line\" id=\"wl-download\">Download answers (JSON)</button></p><div id=\"wl-copy-area\"></div><p class=\"wl-actions\"><button type=\"button\" class=\"link-go\" id=\"{edit_id}\">← Change my answers</button></p>"
    )
}

fn show_screen(html: &str) {
    draw(html);
    say("", false);
    update_chrome();
    focus_heading();
}

fn render_invite() {
    let mut html = if read(|form| form.signup == "sent") {
        title("Step 1 done", "You're on the list.")
            + &paragraph("wl-lead", "Your place is secured. We'll email you about access to Enedi. Nothing more is needed from you.")
    } else {
        title("Preview only", "Sign-ups aren't connected yet in this preview")
            + &paragraph("wl-lead", "Nothing was sent and nothing was stored. Your sign-up is only in this page. Copy or download it so it isn't lost.")
            + &preview_actions("wl-edit-signup")
    };
    html.push_str("<div class=\"wl-invite\"><h4 class=\"wl-group\">Help shape Enedi (about 3 minutes, optional)</h4><p>Three short steps: what you'd use Enedi for, some pricing research, and a little background. Skip anything you like.</p><p class=\"wl-actions\"><button type=\"button\" class=\"btn btn-primary\" id=\"wl-research\">Help shape Enedi →</button><button type=\"button\" class=\"btn btn-line\" id=\"wl-decline\">No thanks, I'm done</button></p></div>");
    show_screen(&html);
}

fn render_done() {
    let (signed_up, answered) = read(|form| (form.signup == "sent", form.research == "sent"));
    let mut html = if signed_up {
        let mut html = title("All done", "Thank you.")
            + &paragraph("wl-lead", "Your place on the waitlist was secured when you joined, at step 1. We'll email you about access to Enedi.");
        if answered {
            html.push_str(&paragraph("wl-note", "Your research answers are in too, and they will help shape what we build. If you ticked the box, we may follow up."));
        } else {
            html.push_str(&paragraph(
                "wl-note",
                "You skipped the research, which is fine. It changes nothing about your place.",
            ));
            html.push_str("<p class=\"wl-actions\"><button type=\"button\" class=\"link-go\" id=\"wl-resume\">Help shape Enedi after all →</button></p>");
        }
        html + &paragraph("wl-lead", "Until then, you can try what is already here.")
    } else {
        title("Preview only", "Finished, but nothing was sent")
            + &paragraph("wl-lead", "Sign-ups aren't connected yet in this preview. Nothing was sent and nothing was stored. Your answers are only in this page. Copy or download them so they aren't lost.")
            + &preview_actions("wl-edit-research")
    };
    html.push_str("<p class=\"wl-links\"><a class=\"link-go\" href=\"slipway-starter.yaml\" download>Download the Slipway starter ↓</a><button type=\"button\" class=\"link-go\" id=\"wl-film\">Watch the walkthrough →</button></p>");
    show_screen(&html);
}

fn answers_json() -> String {
    let stage = if read(|form| form.research == "preview") {
        "research"
    } else {
        "signup"
    };
    serde_json::to_string_pretty(&payload(stage)).unwrap_or_default()
}

fn copy_answers() {
    bind::copy_text(&answers_json(), |copied| {
        let Some(area) = by_id("wl-copy-area") else {
            return;
        };
        if copied {
            area.set_inner_html("");
            return say("Answers copied to the clipboard.", false);
        }
        area.set_inner_html(&format!(
            "<textarea class=\"wl-copy-box\" readonly rows=\"8\" aria-label=\"Your answers as JSON\">{}</textarea>",
            esc(&answers_json())
        ));
        if let Some(text) = bind::find_in(&area, "textarea") {
            let _ = text.focus();
            if let Some(text) = text.dyn_ref::<web_sys::HtmlTextAreaElement>() {
                text.select();
            }
        }
        say(
            "Your browser wouldn't copy automatically. Your answers are selected below.",
            false,
        );
    });
}

fn download_answers() {
    let saved = bind::save_file(
        "enedi-waitlist-answers.json",
        "application/json",
        &answers_json(),
    );
    if saved.is_ok() {
        say("Answers downloaded as enedi-waitlist-answers.json.", false);
    }
}
