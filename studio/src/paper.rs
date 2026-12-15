//! The paper page: an illustrated header over a bone reading column.
//!
//! Ruleset pages read like the pages of a game manual. Tools and decisions sit on the
//! dark rail, toolbar and inspector around them. This module holds the pieces every
//! such page shares so Overview, Engine, Values and the rest are one shell, not a
//! screen each: the hero, the centred column, the summary strip, the list row, the
//! option pills and the labelled section.

use std::path::PathBuf;
use std::sync::OnceLock;

use rune::{Color, El, col, el, row, text, SurfaceFit};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::Studio;
use crate::shell::{self, brass, serif};

/// The packaged woodcut every new ruleset starts from. A ruleset with its own art
/// replaces it; a missing file falls back to a plain dark plate.
const SLIPWAY: &[u8] = include_bytes!("../assets/art/slipway.jpg");

pub const HERO_H: f32 = 127.0;
const READING_W: f32 = 1020.0;

/// Page ground, `#F5E8D0`.
pub fn paper() -> Color {
    shell::color("#F5E8D0")
}

/// Type on paper, `#2B2119`.
pub fn ink() -> Color {
    shell::color("#2B2119")
}

/// Secondary type on paper, `#715F4D`.
pub fn soft() -> Color {
    shell::color("#715F4D")
}

/// A fine rule between rows.
fn rule() -> Color {
    ink().alpha(0.16)
}

/// Positive text on paper. Always paired with a word or a mark.
#[allow(dead_code)]
pub fn good() -> Color {
    shell::color("#486554")
}

fn art() -> Option<rune::Pixels> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    let path = FILE
        .get_or_init(|| {
            let dir = std::env::temp_dir().join("enedi-studio");
            std::fs::create_dir_all(&dir).ok()?;
            let path = dir.join("slipway.jpg");
            let fresh = std::fs::metadata(&path).map(|m| m.len() as usize == SLIPWAY.len()).unwrap_or(false);
            if !fresh {
                std::fs::write(&path, SLIPWAY).ok()?;
            }
            Some(path)
        })
        .as_ref()?;
    crate::pictures::open(path)
}

/// The illustrated header. The art is an edge-to-edge cover; a left-to-right shade keeps the
/// title readable and a 3 px oxblood edge closes it.
pub fn hero(k: &Kit, kicker: &str, title: &str) -> El {
    let shade = shell::color("#17110D");
    let mut plate = col()
        .w_full()
        .h(HERO_H)
        .min_h(HERO_H)
        .fill(shell::ink_deep())
        .clip_soft(0.0);
    if let Some(pixels) = art() {
        plate = plate.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(&pixels, SurfaceFit::Fill)
                .a11y_hidden(),
        );
    }
    plate
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    0.0,
                    [
                        (0.0, shade.alpha(0.97)),
                        (0.26, shade.alpha(0.88)),
                        (0.62, shade.alpha(0.5)),
                        (1.0, shade.alpha(0.12)),
                    ],
                )
                .a11y_hidden(),
        )
        .child(
            col()
                .pin(Some(32.0), Some(0.0), Some(32.0), Some(0.0))
                .justify_end()
                .pb(15.0)
                .gap(2.0)
                .child(
                    text(kicker.to_owned())
                        .font(shell::small_caps(k, 10.0))
                        .color(shell::muted()),
                )
                .child(
                    text(title.to_owned())
                        .font(rune::TextStyle { line_height: 46.0, ..serif(k, 38.0) })
                        .color(shell::bone())
                        .w_full()
                        .min_w(0.0)
                        .truncate_fade(),
                ),
        )
        .child(el().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(3.0).fill(brass()))
        .key("paper-hero")
}

/// A page: the hero, then the reading column centred under it, scrolling together.
pub fn page(k: &Kit, key: &str, kicker: &str, title: &str, body: El) -> El {
    let column = col()
        .w_full()
        .max_w(READING_W)
        .padding(0.0)
        .px(32.0)
        .pt(26.0)
        .pb(48.0)
        .gap(14.0)
        .child(body);
    let sheet = col()
        .w_full()
        .fill(paper())
        .child(hero(k, kicker, title))
        .child(col().w_full().items_center().child(column));
    shell::scrolling(sheet).fill(paper()).key(key.to_owned())
}

/// A small caps section label in the page red.
pub fn label(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(shell::small_caps(k, 13.0))
        .color(brass())
        .w_full()
        .min_w(0.0)
}

/// The lead paragraph of a page.
pub fn lead(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(shell::sans(k, 18.0))
        .color(ink())
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// Supporting text under a title.
pub fn support(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(shell::sans(k, 16.0))
        .color(soft())
        .wrap()
        .w_full()
        .min_w(0.0)
}

pub fn hairline() -> El {
    el().w_full().h(1.0).min_h(1.0).fill(rule())
}

/// One figure of the summary strip: a large number and what it counts.
pub struct Figure {
    pub key: String,
    pub value: String,
    pub name: String,
    pub open: Option<Box<dyn Fn(&mut Studio)>>,
}

impl Figure {
    pub fn new(key: &str, value: impl ToString, name: &str) -> Self {
        Figure { key: key.into(), value: value.to_string(), name: name.into(), open: None }
    }

    pub fn opens(mut self, f: impl Fn(&mut Studio) + 'static) -> Self {
        self.open = Some(Box::new(f));
        self
    }
}

/// Inline figures between a top and a bottom rule. Each one that has a destination is a button.
pub fn summary(k: &Kit, figures: Vec<Figure>) -> El {
    let mut line = row().w_full().gap(36.0).py(12.0).flex_wrap();
    for figure in figures {
        let mut cell = col()
            .gap(0.0)
            .child(
                text(figure.value.clone())
                    .font(serif(k, 31.0))
                    .color(ink()),
            )
            .child(
                text(figure.name.clone())
                    .font(shell::sans(k, 14.0))
                    .color(soft()),
            );
        if let Some(open) = figure.open {
            cell = cell
                .key(format!("summary-{}", figure.key))
                .role("button")
                .label(format!("{}, {}", figure.value, figure.name))
                .hover_fill(ink().alpha(0.05))
                .on_press(move |studio: &mut Studio| open(studio));
        } else {
            cell = cell.key(format!("summary-{}", figure.key));
        }
        line = line.child(cell);
    }
    col().w_full().child(hairline()).child(line).child(hairline())
}

/// A list row: a medal, a serif title, one supporting line, a red tag, and a chevron.
pub fn entry(
    k: &Kit,
    key: String,
    medal: &str,
    title: &str,
    sub: &str,
    tag: &str,
    on: bool,
    open: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut body = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(title.to_owned())
            .font(serif(k, 20.0))
            .color(ink())
            .wrap()
            .w_full()
            .min_w(0.0)
            .key(format!("{key}-name")),
    );
    if !sub.is_empty() {
        body = body.child(support(k, sub));
    }
    let mut line = row().w_full().gap(14.0).py(12.0).pl(6.0).pr(6.0).center_y();
    line = line.child(
        row()
            .size(34.0, 34.0)
            .min_w(34.0)
            .radius(17.0)
            .border(1.5, brass().alpha(if on { 1.0 } else { 0.6 }))
            .fill(if on { brass() } else { Color::TRANSPARENT })
            .center_y()
            .justify_center()
            .child(
                text(medal.to_owned())
                    .font(serif(k, 15.0))
                    .color(if on { shell::bone_2() } else { brass() }),
            ),
    );
    line = line.child(body);
    if !tag.is_empty() {
        line = line.child(
            text(tag.to_owned())
                .font(shell::small_caps(k, 12.0))
                .color(brass())
                .shrink(),
        );
    }
    line = line.child(text("›".to_owned()).font(serif(k, 24.0)).color(brass()).shrink());
    let mut cell = col()
        .w_full()
        .child(
            line.role("button")
                .label(title.to_owned())
                .key(key)
                .hover_fill(ink().alpha(0.05))
                .on_press(move |studio: &mut Studio| open(studio)),
        )
        .child(hairline());
    if on {
        cell = cell.fill(ink().alpha(0.045));
    }
    cell
}

/// A link line, like an entry without a medal: for the inspector's follow lists on paper.
#[allow(dead_code)]
pub fn option_pills(k: &Kit, key: &str, options: Vec<(String, String, bool)>, pick: impl Fn(&mut Studio, &str) + Clone + 'static) -> El {
    let mut rail = row().w_full().gap(6.0).flex_wrap().role("tablist");
    for (id, name, on) in options {
        let chosen = id.clone();
        let action = pick.clone();
        rail = rail.child(
            Button::new(name.clone())
                .variant(if on { ButtonVariant::Submit } else { ButtonVariant::Outline })
                .on_press(move |studio: &mut Studio| action(studio, &chosen))
                .build(k)
                .key(format!("{key}-{id}"))
                .role("tab")
                .label(name)
                .checked(on),
        );
    }
    rail
}
