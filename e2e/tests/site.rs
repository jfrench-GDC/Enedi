//! The website, which is the light-mode reference for the brand. It needs `bash web/build.sh` first.

use enedi_browser::{in_every_browser, keys, pause, root, until, Kind, Page, Query, Relay};
use serde_json::json;

in_every_browser!(
    the_homepage_is_the_light_press,
    the_demo_opens_a_place_from_the_keyboard,
    the_waitlist_opens_from_the_keyboard,
    reopening_the_waitlist_keeps_the_preview_invite,
    finishing_the_research_does_not_ask_for_the_email_again,
    the_walkthrough_film_opens_from_the_keyboard,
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

fn the_demo_opens_a_place_from_the_keyboard(kind: Kind) {
    let page = homepage(kind);
    is_light_press(&page);
    let first = Query::css("#minster-map button").nth(0);
    page.wait(15, &first);
    page.focus(&first);
    let focused = "return find(arguments[0])[0] === document.activeElement";
    assert_eq!(
        page.eval(focused, json!([{ "css": "#minster-map button", "nth": 0 }])),
        true
    );
    page.type_text(&keys::ENTER.to_string());
    page.wait(5, &first.and_css("#minster-map button[aria-pressed=true]"));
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

fn sign_up(page: &Page) {
    page.press_for(&Query::css("#waitlist-open"), &Query::css("#wl-email"));
    page.press(&Query::css("#wl-email"));
    page.type_text("ada@example.com");
    for box_ in [
        "input[name=roles][value=player]",
        "input[name=consent_email]",
    ] {
        page.press(&Query::css(box_));
        page.wait(5, &Query::css(&format!("{box_}:checked")));
    }
    page.press(&Query::css("#wl-next"));
}

fn reopening_the_waitlist_keeps_the_preview_invite(kind: Kind) {
    let page = homepage(kind);
    sign_up(&page);
    says(&page, "#wl-step-title", "Sign-ups aren't connected yet");
    page.press(&Query::css("[data-wl-close]"));
    page.press(&Query::css("#waitlist-open"));
    says(&page, "#wl-step-title", "Sign-ups aren't connected yet");
    assert_eq!(page.count(&Query::css("#wl-email")), 0);
}

fn finishing_the_research_does_not_ask_for_the_email_again(kind: Kind) {
    let page = homepage(kind);
    sign_up(&page);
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
