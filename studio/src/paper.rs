//! The paper page: an illustrated header over a bone reading column.
//!
//! Ruleset pages read like the pages of a game manual. Tools and decisions sit on the
//! dark rail, toolbar and inspector around them. This module holds the pieces every
//! such page shares so Overview, Engine, Values and the rest are one shell, not a
//! screen each: the hero, the centred column, the summary strip, the list row, the
//! option pills and the labelled section.

use std::path::PathBuf;
use std::sync::OnceLock;

use rune::{Color, El, SurfaceFit, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::Studio;
use crate::shell::{self, brass, serif};

/// The packaged woodcut every new ruleset starts from. A ruleset with its own art
/// replaces it; a missing file falls back to a plain dark plate.
const SLIPWAY: &[u8] = include_bytes!("../assets/art/slipway.jpg");

pub const HERO_H: f32 = 128.0;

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
pub fn rule() -> Color {
    ink().alpha(0.16)
}

fn art() -> Option<rune::Pixels> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    crate::pictures::open(FILE.get_or_init(packaged_art).as_ref()?)
}

/// The image cache reads files, so the packaged art becomes one.
#[cfg(not(target_arch = "wasm32"))]
fn packaged_art() -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("enedi-studio");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("slipway.jpg");
    let fresh = std::fs::metadata(&path)
        .map(|m| m.len() as usize == SLIPWAY.len())
        .unwrap_or(false);
    if !fresh {
        std::fs::write(&path, SLIPWAY).ok()?;
    }
    Some(path)
}

/// A page has no files. Its cache reads addresses.
#[cfg(target_arch = "wasm32")]
fn packaged_art() -> Option<PathBuf> {
    crate::net::object_url(SLIPWAY).ok().map(Into::into)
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
                    text(kicker.to_uppercase())
                        .font(shell::sans(k, 11.0))
                        .color(shell::muted()),
                )
                .child(
                    text(title.to_owned())
                        .font(rune::TextStyle {
                            line_height: 50.0,
                            ..serif(k, 43.0)
                        })
                        .color(shell::bone())
                        .w_full()
                        .min_w(0.0)
                        .truncate_fade(),
                ),
        )
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(3.0)
                .fill(brass()),
        )
        .key("paper-hero")
}

/// One answer in a list where exactly one is taken: a mark, a name and a line about it.
pub fn choice(
    k: &Kit,
    key: String,
    name: &str,
    says: &str,
    on: bool,
    press: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut words = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(name.to_string())
            .font(serif(k, 19.0))
            .color(ink())
            .wrap()
            .min_w(0.0),
    );
    if !says.trim().is_empty() {
        words = words.child(
            text(says.trim().to_string())
                .font(shell::sans(k, 14.0))
                .color(soft())
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    let mut dot = el()
        .size(16.0, 16.0)
        .shrink()
        .radius(8.0)
        .border(1.0, if on { brass() } else { soft() })
        .center();
    if on {
        dot = dot.child(el().size(8.0, 8.0).radius(4.0).fill(brass()));
    }
    row()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .px(12.0)
        .py(9.0)
        .radius(2.0)
        .border(1.0, if on { brass() } else { ink().alpha(0.16) })
        .hover_fill(shell::bone_2())
        .child(dot)
        .child(words)
        .role("radio")
        .label(name.to_string())
        .checked(on)
        .focusable(true)
        .press_on_return()
        .on_press(press)
        .key(key)
}

/// A page: the hero across the paper, then a reading column up to 1250px that shrinks to the remaining width.
pub fn page(k: &Kit, key: &str, kicker: &str, title: &str, body: El) -> El {
    let column = col()
        .w_full()
        .max_w(1250.0)
        .min_w(0.0)
        .shrink()
        .padding(0.0)
        .px(34.0)
        .pt(23.0)
        .pb(65.0)
        .gap(12.0)
        .child(body);
    let sheet = col()
        .w_full()
        .min_w(0.0)
        .fill(paper())
        .child(hero(k, kicker, title))
        .child(row().w_full().min_w(0.0).justify_center().child(column));
    shell::scrolling(sheet).fill(paper()).key(key.to_owned())
}

/// A section heading, the same size as the workbench's h2.
pub fn section_title(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(shell::serif(k, 27.0))
        .color(ink())
        .min_w(0.0)
}

/// A small caps section label in the page red.
pub fn label(k: &Kit, value: &str) -> El {
    text(value.to_uppercase())
        .font(shell::sans(k, 11.0))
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
        Figure {
            key: key.into(),
            value: value.to_string(),
            name: name.into(),
            open: None,
        }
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
                    .color(brass()),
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
    col()
        .w_full()
        .child(hairline())
        .child(line)
        .child(hairline())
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
            .font(serif(k, 21.0))
            .color(ink())
            .wrap()
            .w_full()
            .min_w(0.0)
            .key(format!("{key}-name")),
    );
    if !sub.is_empty() {
        body = body.child(support(k, sub));
    }
    let mut line = row().w_full().gap(17.0).py(13.0).px(9.0).center_y();
    line = line.child(
        row()
            .size(35.0, 35.0)
            .min_w(35.0)
            .radius(18.0)
            .border(1.0, if on { brass() } else { shell::color("#A88965") })
            .fill(if on { brass() } else { Color::TRANSPARENT })
            .center_y()
            .justify_center()
            .child(text(medal.to_owned()).font(serif(k, 18.0)).color(if on {
                shell::bone()
            } else {
                ink()
            })),
    );
    line = line.child(body);
    if !tag.is_empty() {
        line = line.child(
            text(tag.to_owned())
                .font(shell::sans(k, 14.0))
                .color(soft())
                .shrink(),
        );
    }
    line = line.child(
        text("›".to_owned())
            .font(serif(k, 22.0))
            .color(soft())
            .shrink(),
    );
    let mut cell = col()
        .w_full()
        .child(
            line.role("button")
                .label(title.to_owned())
                .key(key)
                .focusable(true)
                .press_on_return()
                .hover_fill(shell::color("#FFF6E4"))
                .on_press(move |studio: &mut Studio| open(studio)),
        )
        .child(hairline());
    if on {
        cell = cell
            .fill(shell::color("#FFF6E4"))
            .border_sides([0.0, 0.0, 0.0, 3.0], brass());
    }
    cell
}

/// The mockup's page tabs: quiet text, a red underline on the open one.
pub fn underline_tabs(
    k: &Kit,
    key: &str,
    tabs: &[(&str, &str)],
    current: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let mut rail = row()
        .w_full()
        .gap(23.0)
        .px(4.0)
        .flex_wrap()
        .border_sides([0.0, 0.0, 1.0, 0.0], rule())
        .role("tablist")
        .key(format!("{key}-bar"));
    for (id, name) in tabs {
        let on = *id == current;
        let chosen = (*id).to_string();
        let action = pick.clone();
        rail = rail.child(
            col()
                .gap(9.0)
                .pt(12.0)
                .role("tab")
                .label(*name)
                .checked(on)
                .focusable(true)
                .key(format!("{key}-{id}"))
                .focusable(true)
                .press_on_return()
                .on_press(move |studio: &mut Studio| action(studio, &chosen))
                .child(
                    text((*name).to_owned())
                        .font(shell::sans(k, 16.0))
                        .color(if on { brass() } else { soft() }),
                )
                .child(
                    el().h(3.0)
                        .w_full()
                        .fill(if on { brass() } else { Color::TRANSPARENT }),
                ),
        );
    }
    rail
}

/// Inspector heading. The mockup's aside title is Fell at 29px.
pub fn side_title(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(shell::serif(k, 29.0))
        .color(if k.dark { shell::bone() } else { ink() })
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// A button drawn for the paper page or the dark inspector, not the app kit's own plate.
pub fn command(
    k: &Kit,
    label: &str,
    key: impl Into<String>,
    red: bool,
    wide: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    let fill = if red {
        brass()
    } else {
        shell::color("#FFF5E4")
    };
    let fg = if red { shell::bone() } else { ink() };
    let edge = if red {
        brass()
    } else {
        shell::color("#CBB498")
    };
    let mut button = row()
        .h(36.0)
        .min_h(36.0)
        .px(14.0)
        .center_y()
        .justify_center()
        .fill(fill)
        .border(1.0, edge)
        .radius(2.0)
        .child(text(label.to_owned()).font(shell::sans(k, 15.0)).color(fg))
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .press_on_return()
        .key(key.into())
        .hover_fill(if red {
            shell::color("#6E1916")
        } else {
            shell::color("#FFF6E5")
        })
        .on_press(move |studio: &mut Studio| on_press(studio));
    if wide {
        button = button.w_full();
    }
    button
}

/// A full-width inspector button. The selected one is the page red.
pub fn side_button(
    k: &Kit,
    label: &str,
    key: impl Into<String>,
    on: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    let fill = if on { brass() } else { shell::color("#241E19") };
    let edge = if on { brass() } else { shell::color("#57473A") };
    // A long label wraps inside the button instead of running out of both sides.
    let long = label.chars().count() > 30;
    let mut words = text(label.to_owned())
        .font(shell::sans(k, 15.0))
        .color(shell::bone());
    if long {
        words = words.wrap().grow(1.0).min_w(0.0);
    }
    row()
        .w_full()
        .min_h(38.0)
        .px(12.0)
        .py(if long { 8.0 } else { 0.0 })
        .center_y()
        .justify_center()
        .fill(fill)
        .border(1.0, edge)
        .radius(2.0)
        .child(words)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .key(key.into())
        .focusable(true)
        .press_on_return()
        .hover_fill(if on {
            shell::color("#6E1916")
        } else {
            shell::color("#372A21")
        })
        .on_press(move |studio: &mut Studio| on_press(studio))
}

/// A link line, like an entry without a medal: for the inspector's follow lists on paper.
pub fn option_pills(
    k: &Kit,
    key: &str,
    options: Vec<(String, String, bool)>,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let mut rail = row().w_full().gap(6.0).flex_wrap().role("tablist");
    for (id, name, on) in options {
        let chosen = id.clone();
        let action = pick.clone();
        rail = rail.child(
            Button::new(name.clone())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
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
