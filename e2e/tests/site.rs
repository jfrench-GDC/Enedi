//! The website, which is the light-mode reference for the brand. It needs `bash web/build.sh` first.

use enedi_browser::{in_every_browser, keys, pause, root, until, Kind, Page, Query, Relay};
use serde_json::{json, Value};

in_every_browser!(
    the_homepage_is_the_light_press,
    the_demo_opens_a_place_from_the_keyboard,
    the_page_starts_when_a_background_start_never_ends,
    the_waitlist_opens_from_the_keyboard,
    reopening_the_waitlist_keeps_the_preview_invite,
    finishing_the_research_does_not_ask_for_the_email_again,
    the_walkthrough_film_opens_from_the_keyboard,
    the_headings_come_into_view_and_the_demo_plays_to_its_end,
    a_press_while_the_first_dice_fly_counts,
    charles_can_lose_and_try_again,
    the_waitlist_says_what_is_missing_beside_each_question,
    the_waitlist_keeps_a_radio_answer_and_hands_over_the_answers_as_a_file,
    a_signup_that_fails_to_send_keeps_what_was_typed_and_can_be_tried_again,
);

fn homepage(kind: Kind) -> Page {
    let page = Page::open(kind, Relay::folder(&root().join("site")), 1280, 720);
    page.goto("/");
    page
}

/// Presses Enter on a control until it opens what it should. The page's program loads after the page, and a key
/// pressed before then does nothing.
fn enter_for(page: &Page, query: &Query, sign: &Query) {
    let open = || {
        page.place(sign)
            .is_some_and(|[_, _, w, h]| w > 0.0 && h > 0.0)
    };
    until(
        20,
        &format!("Enter on {query:?} never showed {sign:?}"),
        || {
            page.focus(query);
            page.type_text(&keys::ENTER.to_string());
            (0..10)
                .any(|_| {
                    pause(100);
                    open()
                })
                .then_some(())
        },
    );
}

/// On the page and big enough to see.
fn shown(page: &Page, query: &Query) {
    until(5, &format!("{query:?} does not show"), || {
        page.place(query)
            .filter(|[_, _, w, h]| *w > 0.0 && *h > 0.0)
    });
}

fn says(page: &Page, css: &str, words: &str) {
    let query = Query::css(css);
    let mut said = None;
    until(5, &format!("{css} does not say {words:?}"), || {
        said = page.value(&query);
        said.as_ref()?.contains(words).then_some(())
    });
}

fn is_light_press(page: &Page) {
    let look = page.eval(
        "return [document.body.className, getComputedStyle(document.body).backgroundColor]",
        json!([]),
    );
    assert!(look[0].as_str().unwrap_or("").contains("press"), "{look}");
    assert_eq!(look[1], "rgb(245, 232, 208)");
}

fn the_homepage_is_the_light_press(kind: Kind) {
    let page = homepage(kind);
    is_light_press(&page);
    let alt = page.eval(
        "return document.querySelector('.mast-name img').alt",
        json!([]),
    );
    assert_eq!(alt, "Enedi Engine");
    shown(&page, &Query::css(".stones img"));
    shown(
        &page,
        &Query::role("link", "Play the demo").and_css(".hero *"),
    );
}

/// The first place is open before anything is pressed, so this opens the one after it.
fn the_demo_opens_a_place_from_the_keyboard(kind: Kind) {
    let page = homepage(kind);
    is_light_press(&page);
    let causeway = "#minster-map [data-place=the-causeway]";
    let open = Query::css(&format!("{causeway}[aria-pressed=true]"));
    assert!(!page.has(&open));
    enter_for(&page, &Query::css(causeway), &open);
}

/// WebKitGTK sometimes never finishes starting a program in the background. Here that happens every time.
fn the_page_starts_when_a_background_start_never_ends(kind: Kind) {
    let page = homepage(kind);
    page.eval(
        "const ask = new XMLHttpRequest();
         ask.open('GET', '/', false);
         ask.send();
         const frame = document.createElement('iframe');
         frame.id = 'stalled';
         frame.srcdoc = ask.responseText.replace('<head>', `<head><base href='/'><script>
             WebAssembly.instantiate = WebAssembly.instantiateStreaming = () => new Promise(() => {});
             document.documentElement.dataset.stalled = 'yes';
         </script>`);
         document.body.append(frame)",
        json!([]),
    );
    until(20, "the page's program never started", || {
        let started = page.eval(
            "const inside = document.querySelector('#stalled').contentDocument;
             return inside?.documentElement?.dataset.stalled === 'yes'
                 && !!inside.querySelector('#minster-map [data-place=the-town-square][aria-pressed=true]')",
            json!([]),
        );
        (started == true).then_some(())
    });
}

fn the_waitlist_opens_from_the_keyboard(kind: Kind) {
    let page = homepage(kind);
    enter_for(
        &page,
        &Query::css("#waitlist-open"),
        &Query::css("#waitlist"),
    );
    shown(&page, &Query::css("#wl-email"));
}

fn tick(page: &Page, css: &str) {
    page.press(&Query::css(css));
    page.wait(5, &Query::css(&format!("{css}:checked")));
}

fn sign_up(page: &Page, role: &str) {
    page.press_for(&Query::css("#waitlist-open"), &Query::css("#wl-email"));
    page.press(&Query::css("#wl-email"));
    page.type_text("ada@example.com");
    tick(page, &format!("input[name=roles][value={role}]"));
    tick(page, "input[name=consent_email]");
    page.press(&Query::css("#wl-next"));
}

fn reopening_the_waitlist_keeps_the_preview_invite(kind: Kind) {
    let page = homepage(kind);
    sign_up(&page, "player");
    says(&page, "#wl-step-title", "Sign-ups aren't connected yet");
    page.press(&Query::css("[data-wl-close]"));
    page.press(&Query::css("#waitlist-open"));
    says(&page, "#wl-step-title", "Sign-ups aren't connected yet");
    assert_eq!(page.count(&Query::css("#wl-email")), 0);
}

fn finishing_the_research_does_not_ask_for_the_email_again(kind: Kind) {
    let page = homepage(kind);
    sign_up(&page, "player");
    page.press(&Query::css("#wl-research"));
    until(5, "the next step has no Next or Finish", || {
        let words = page.value(&Query::css("#wl-next"))?;
        (words.contains("Next") || words.contains("Finish")).then_some(())
    });
    page.press(&Query::css("#wl-rest"));
    says(&page, "#wl-step-title", "Finished, but nothing was sent");
    let status = page.value(&Query::css("#wl-status")).unwrap_or_default();
    assert!(!status.contains("Enter your email address."), "{status}");
}

fn the_walkthrough_film_opens_from_the_keyboard(kind: Kind) {
    let page = homepage(kind);
    enter_for(
        &page,
        &Query::css("button.film-open[data-film]"),
        &Query::css("#walkthrough"),
    );
}

fn offered(page: &Page) -> Value {
    page.eval(
        "return document.querySelector('#actions').innerHTML",
        json!([]),
    )
}

/// Plays the demo with dice that always fall high or always low. Always the first thing the page offers.
fn plays_to_its_end(kind: Kind, luck: f64, button: &str) -> Page {
    let page = homepage(kind);
    // Firefox runs a driver's script beside the page, not in it, so the page gets a script of its own.
    page.eval(
        "const script = document.createElement('script');
         script.textContent = `Math.random = () => ${arguments[0]}`;
         document.head.append(script)",
        json!([luck]),
    );
    page.wait(15, &Query::css("#theater"));
    page.press_for(
        &Query::role_like("button", "Question the skiffman"),
        &Query::role_like("button", "Ask for his knife"),
    );
    let again = Query::role_like("button", button);
    let mut turns = 0;
    until(100, "the demo never ends", || {
        if !page.has(&again) && turns < 80 {
            let before = offered(&page);
            page.press(&Query::css("#actions .act").nth(0));
            turns += 1;
            // The last press takes the choices away, so look again only once this one has been taken in.
            until(5, "a press changes nothing", || {
                (offered(&page) != before).then_some(())
            });
        }
        page.has(&again).then_some(())
    });
    page
}

/// The first dice fly for a second and a half once they come into view, and the choices look ready meanwhile.
fn a_press_while_the_first_dice_fly_counts(kind: Kind) {
    let page = homepage(kind);
    until(15, "the first dice never fly", || {
        // Pictures that load late push the dice away again, so each look brings them back.
        let taken = page.eval(
            "const pool = document.querySelector('#pool');
             pool.scrollIntoView({ block: 'center', behavior: 'instant' });
             if (!pool.querySelector('.in-flight')) return null;
             const actions = document.querySelector('#actions'), before = actions.innerHTML;
             actions.querySelector('.act').click();
             return actions.innerHTML !== before && !pool.querySelector('.in-flight')",
            json!([]),
        );
        (!taken.is_null()).then(|| assert_eq!(taken, true, "the press was lost"))
    });
    assert_eq!(page.errors(), Vec::<String>::new());
}

fn charles_can_lose_and_try_again(kind: Kind) {
    let page = plays_to_its_end(kind, 0.0, "^Try again");
    assert_eq!(page.errors(), Vec::<String>::new());
}

fn the_headings_come_into_view_and_the_demo_plays_to_its_end(kind: Kind) {
    let page = plays_to_its_end(kind, 0.99, "^Play again");
    let headings = page.eval(
        "return document.querySelectorAll('.reveal').length",
        json!([]),
    );
    let headings = headings.as_u64().unwrap_or(0);
    assert!(headings > 0);
    for at in 0..headings {
        until(5, &format!("heading {at} stays hidden"), || {
            let seen = page.eval(
                "const heading = document.querySelectorAll('.reveal')[arguments[0]];
                 heading.scrollIntoView({ block: 'center', behavior: 'instant' });
                 return getComputedStyle(heading).opacity",
                json!([at]),
            );
            (seen == "1").then_some(())
        });
    }
    assert_eq!(page.errors(), Vec::<String>::new());
}

fn has_focus(page: &Page, id: &str) {
    until(5, &format!("{id} never has the focus"), || {
        let at = page.eval("return document.activeElement.id", json!([]));
        (at == id).then_some(())
    });
}

fn the_waitlist_says_what_is_missing_beside_each_question(kind: Kind) {
    let page = homepage(kind);
    page.press_for(&Query::css("#waitlist-open"), &Query::css("#wl-email"));
    has_focus(&page, "wl-step-title");
    page.press(&Query::css("#wl-next"));
    says(&page, "#wl-email-err", "Enter your email address.");
    says(&page, "#wl-roles-err", "Choose at least one.");
    says(
        &page,
        "#wl-status",
        "3 answers are needed before you continue.",
    );
    has_focus(&page, "wl-email");
    assert!(page.has(&Query::css("#wl-email[aria-invalid=true]")));
    page.type_text("ada@example.com");
    until(5, "the answered question still complains", || {
        let [_, _, w, h] = page.place(&Query::css("#wl-email-err")).unwrap_or_default();
        (w * h == 0.0).then_some(())
    });
}

fn the_waitlist_keeps_a_radio_answer_and_hands_over_the_answers_as_a_file(kind: Kind) {
    let page = homepage(kind);
    let maybe = "input[name=gm_sell][value=maybe]";
    sign_up(&page, "gm");
    page.press(&Query::css("#wl-research"));
    tick(&page, maybe);
    page.press(&Query::css("#wl-next"));
    until(5, "the three earnings are not on the page", || {
        let shown = page.eval(
            "return document.querySelectorAll('[data-earnings]').length",
            json!([]),
        );
        (shown == 3).then_some(())
    });
    page.press(&Query::css("#wl-back"));
    page.wait(5, &Query::css(&format!("{maybe}:checked")));
    page.press(&Query::css("#wl-rest"));
    page.press(&Query::css("#wl-download"));
    let (_, saved) = until(5, "no file is handed over", || page.downloads().pop());
    let saved: Value = serde_json::from_str(&saved).expect("a JSON file");
    assert_eq!(saved["answers"], json!({ "gm_sell": "maybe" }));
    assert_eq!(saved["pricing_experiment"]["shown"], true);
}

fn a_signup_that_fails_to_send_keeps_what_was_typed_and_can_be_tried_again(kind: Kind) {
    let page = homepage(kind);
    page.relay.answer_posts("/collect", [500, 200]);
    page.eval(
        "document.querySelector('#wl-form').setAttribute('data-endpoint', '/collect')",
        json!([]),
    );
    sign_up(&page, "player");
    says(&page, "#wl-status", "We couldn't save your place");
    let typed = page.value(&Query::css("#wl-email"));
    assert_eq!(typed.as_deref(), Some("ada@example.com"));
    says(&page, "#wl-next", "Try again");
    page.press(&Query::css("#wl-next"));
    says(&page, "#wl-step-title", "You're on the list.");
    assert_eq!(page.relay.sent("/collect").len(), 2);
}
