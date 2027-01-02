//! The shared parts every page is built from.
//!
//! One place for the things that had a different look on each screen: three ranks of
//! button, one style of tab, a two-way switch, a list row, a labelled field, a details
//! panel, and the empty, loading and message states. Each part takes the `Kit` of the
//! ground it sits on and draws for that ground, paper or ink, so a page never picks
//! colours for a control itself.
//!
//! Sizes come from `design/system`: a control is 36 high, gaps are 4, 6, 8, 12, 16 or 24,
//! corners are square, and no text is smaller than 13.

use rune::{Color, El, col, el, row, text};
use rune_kit::Kit;

use crate::model::Studio;
use crate::shell;

/// The height of every button, tab, switch and one-line field.
pub const CONTROL_H: f32 = 36.0;
/// The smallest text any part draws.
pub const SMALLEST: f32 = 13.0;

/// The five sizes of type. A page uses these and no size between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Type {
    /// A page's name. One per page.
    Title,
    /// A section inside a page, or a panel's name.
    Heading,
    /// Reading text and the values in fields.
    Body,
    /// Labels, buttons, tabs and rows' second lines.
    Label,
    /// Counts, dates and other fine print.
    Fine,
}

impl Type {
    pub fn size(self) -> f32 {
        match self {
            Type::Title => 29.0,
            Type::Heading => 21.0,
            Type::Body => 17.0,
            Type::Label => 15.0,
            Type::Fine => SMALLEST,
        }
    }

    pub fn style(self, k: &Kit) -> rune::TextStyle {
        match self {
            Type::Title | Type::Heading => shell::serif(k, self.size()),
            _ => shell::sans(k, self.size()),
        }
    }
}

/// Main text on the Kit's ground.
pub fn ink(k: &Kit) -> Color {
    if k.dark {
        shell::bone()
    } else {
        crate::paper::ink()
    }
}

/// Second-rank text on the Kit's ground. Both pass 4.5:1.
pub fn soft(k: &Kit) -> Color {
    if k.dark {
        shell::muted()
    } else {
        crate::paper::soft()
    }
}

/// A fine line between things on the Kit's ground.
pub fn line(k: &Kit) -> Color {
    ink(k).alpha(if k.dark { 0.14 } else { 0.16 })
}

/// The outline of a control. Stronger than [`line`], so a button reads as a button.
fn outline(k: &Kit) -> Color {
    ink(k).alpha(outline_alpha(k))
}

/// Paper needs more ink than the table does for an edge to reach 3 to 1.
fn outline_alpha(k: &Kit) -> f32 {
    if k.dark { 0.45 } else { 0.6 }
}

/// A faint wash for hover and for the selected row.
fn wash(k: &Kit) -> Color {
    ink(k).alpha(0.07)
}

/// Text in one of the five sizes, in the ground's main colour.
pub fn words(k: &Kit, size: Type, value: &str) -> El {
    text(value.to_owned())
        .font(size.style(k))
        .color(ink(k))
        .wrap()
        .min_w(0.0)
}

/// The same in the second-rank colour.
pub fn quiet_words(k: &Kit, size: Type, value: &str) -> El {
    words(k, size, value).color(soft(k))
}

/// How much a button matters. A task has one `Main` button and no more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rank {
    /// The next step of the task: filled red.
    Main,
    /// Any other action: an outline.
    Normal,
    /// An action that can be ignored: words only.
    Quiet,
    /// An action that removes something: an outline in the warning colour.
    Danger,
}

fn danger(k: &Kit) -> Color {
    // The design system's danger text for each ground.
    if k.dark {
        shell::color("#F0A090")
    } else {
        shell::color("#8E241C")
    }
}

/// A button. `key` names it for tests and for the keyboard.
pub fn button(
    k: &Kit,
    rank: Rank,
    label: &str,
    key: impl Into<String>,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    button_gated(k, rank, label, key, true, on_press)
}

/// A button that can be switched off. Off, it keeps its place and stands back.
pub fn button_gated(
    k: &Kit,
    rank: Rank,
    label: &str,
    key: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    let (fill, fg, edge) = match rank {
        Rank::Main => (shell::brass(), shell::bone(), shell::brass()),
        Rank::Normal => (Color::TRANSPARENT, ink(k), outline(k)),
        Rank::Quiet => (Color::TRANSPARENT, ink(k), Color::TRANSPARENT),
        Rank::Danger => (Color::TRANSPARENT, danger(k), danger(k).alpha(0.6)),
    };
    let mut face = row()
        .h(CONTROL_H)
        .min_h(CONTROL_H)
        .px(if rank == Rank::Quiet { 8.0 } else { 16.0 })
        .center_y()
        .justify_center()
        .fill(fill)
        .border(1.0, edge)
        .child(text(label.to_owned()).font(Type::Label.style(k)).color(fg))
        .role("button")
        .label(label.to_owned())
        .key(key.into());
    if enabled {
        face = face
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 2.0, focus(k))
            .on_press(move |studio: &mut Studio| on_press(studio));
        face = if rank == Rank::Main {
            face.hover_brightness(0.88)
        } else {
            face.hover_fill(wash(k))
        };
    } else {
        face = face.disabled(true).opacity(0.45);
    }
    face
}

/// The keyboard ring for each ground, from the design system.
fn focus(k: &Kit) -> Color {
    if k.dark {
        shell::bone()
    } else {
        shell::brass()
    }
}

/// A row of buttons with the design system's gap. Put the `Main` one first.
pub fn actions(buttons: Vec<El>) -> El {
    row().gap(8.0).center_y().flex_wrap().children(buttons)
}

/// Page tabs: plain words, a line under the open one. `tabs` is `(id, name)`.
///
/// Use tabs to move between views of the same thing. For a choice between two or three
/// settings use [`switch`].
pub fn tabs(
    k: &Kit,
    key: &str,
    tabs: &[(&str, &str)],
    current: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    // On ink the red is too dark for words, so the open tab is bone with a red line.
    let open = if k.dark {
        shell::bone()
    } else {
        shell::brass()
    };
    let mut rail = row()
        .w_full()
        .gap(24.0)
        .flex_wrap()
        .border_sides([0.0, 0.0, 1.0, 0.0], line(k))
        .role("tablist")
        .focus_group()
        .key(format!("{key}-bar"));
    for (id, name) in tabs {
        let on = *id == current;
        let chosen = (*id).to_string();
        let action = pick.clone();
        rail = rail.child(
            col()
                .h(CONTROL_H)
                .justify_between()
                .role("tab")
                .label(*name)
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .focus_ring(2.0, 2.0, focus(k))
                .key(format!("{key}-{id}"))
                .on_press(move |studio: &mut Studio| action(studio, &chosen))
                .child(el().h(3.0))
                .child(
                    text((*name).to_owned())
                        .font(Type::Label.style(k))
                        .color(if on { open } else { soft(k) }),
                )
                .child(el().h(3.0).w_full().fill(if on {
                    shell::brass()
                } else {
                    Color::TRANSPARENT
                })),
        );
    }
    rail
}

/// A joined set of two to four choices where one is always on. `options` is `(id, name)`.
pub fn switch(
    k: &Kit,
    key: &str,
    options: &[(&str, &str)],
    current: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    // The edge is drawn over the rail, so the cells are inset by its width.
    let mut rail = row()
        .h(CONTROL_H)
        .padding(1.0)
        .border(1.0, outline(k))
        .role("radiogroup")
        .focus_group()
        .key(format!("{key}-switch"));
    for (id, name) in options {
        let on = *id == current;
        let chosen = (*id).to_string();
        let action = pick.clone();
        let mut cell = row()
            .h(CONTROL_H - 2.0)
            .px(12.0)
            .center_y()
            .justify_center()
            .role("radio")
            .label(*name)
            .checked(on)
            .focusable(true)
            .focus_selected(on)
            .press_on_return()
            .focus_ring(2.0, -2.0, focus(k))
            .key(format!("{key}-{id}"))
            .on_press(move |studio: &mut Studio| action(studio, &chosen))
            .child(
                text((*name).to_owned())
                    .font(Type::Label.style(k))
                    .color(if on { ground(k) } else { ink(k) }),
            );
        cell = if on {
            cell.fill(ink(k))
        } else {
            cell.hover_fill(wash(k))
        };
        rail = rail.child(cell);
    }
    rail
}

/// The colour of the ground the Kit is drawn for.
fn ground(k: &Kit) -> Color {
    if k.dark {
        shell::ink()
    } else {
        crate::paper::paper()
    }
}

/// One row of a list: a name, a second line, and something at the far end such as a
/// count or a date. The selected row has a red edge and a faint wash.
pub fn list_row(
    k: &Kit,
    key: impl Into<String>,
    name: &str,
    note: &str,
    end: &str,
    selected: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut lines = col()
        .gap(4.0)
        .grow(1.0)
        .min_w(0.0)
        .child(words(k, Type::Body, name));
    if !note.is_empty() {
        lines = lines.child(quiet_words(k, Type::Label, note));
    }
    let mut inner = row()
        .grow(1.0)
        .min_w(0.0)
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(lines);
    if !end.is_empty() {
        inner = inner.child(
            text(end.to_owned())
                .font(Type::Fine.style(k))
                .color(soft(k)),
        );
    }
    let face = row()
        .w_full()
        .min_h(44.0)
        .items_stretch()
        .border_sides([0.0, 0.0, 1.0, 0.0], line(k))
        .role("listitem")
        .label(
            [name, note, end]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        )
        .checked(selected)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, focus(k))
        .key(key.into())
        .on_press(move |studio: &mut Studio| on_press(studio))
        .child(el().w(3.0).fill(if selected {
            shell::brass()
        } else {
            Color::TRANSPARENT
        }))
        .child(inner);
    if selected {
        face.fill(wash(k))
    } else {
        face.hover_fill(wash(k))
    }
}

/// How wide a field is. A field is as wide as what goes in it, not as wide as the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    /// A number or a short code.
    Short,
    /// A name or a single line.
    Name,
    /// A sentence or a paragraph, up to a comfortable line length.
    Prose,
}

impl Width {
    pub fn px(self) -> f32 {
        match self {
            Width::Short => 120.0,
            Width::Name => 320.0,
            Width::Prose => 560.0,
        }
    }
}

/// A label over a control, with an optional line of help under it. The label sits above
/// the control on every page, so forms line up and read top to bottom.
pub fn field(k: &Kit, label: &str, help: &str, width: Width, control: El) -> El {
    let mut stack = col()
        .gap(6.0)
        .w_full()
        .max_w(width.px())
        .child(
            text(label.to_owned())
                .font(Type::Label.style(k))
                .color(ink(k)),
        )
        .child(control);
    if !help.is_empty() {
        stack = stack.child(quiet_words(k, Type::Fine, help));
    }
    stack
}

/// A group of fields under one heading, so a long form reads as a few short ones.
pub fn group(k: &Kit, heading: &str, fields: Vec<El>) -> El {
    col()
        .w_full()
        .gap(16.0)
        .pb(24.0)
        .child(words(k, Type::Heading, heading))
        .children(fields)
}

/// The panel that shows what is selected: its kind, its name, then its fields and, at
/// the foot, its actions. Every details panel has this order.
pub fn details(k: &Kit, kind: &str, name: &str, body: Vec<El>, foot: Vec<El>) -> El {
    let mut panel = col()
        .w_full()
        .gap(16.0)
        .child(
            col()
                .gap(4.0)
                .w_full()
                .child(
                    text(kind.to_owned())
                        .font(shell::small_caps(k, SMALLEST))
                        .color(soft(k)),
                )
                .child(words(k, Type::Heading, name)),
        )
        .children(body);
    if !foot.is_empty() {
        panel = panel.child(
            row()
                .w_full()
                .pt(12.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], line(k))
                .child(actions(foot)),
        );
    }
    panel
}

/// What a page shows when it has nothing yet: what goes here, and the one way to start.
pub fn empty(k: &Kit, key: &str, title: &str, body: &str, action: Option<El>) -> El {
    let mut stack = col()
        .w_full()
        .gap(8.0)
        .px(24.0)
        .py(32.0)
        .items_center()
        .border(1.0, line(k))
        .role("status")
        .label(title.to_owned())
        .key(key.to_owned())
        .child(words(k, Type::Heading, title))
        .child(
            col()
                .max_w(Width::Prose.px())
                .child(quiet_words(k, Type::Body, body)),
        );
    if let Some(action) = action {
        stack = stack.child(el().h(8.0)).child(action);
    }
    stack
}

/// What a page shows while it waits. It says what is loading, never only "Loading".
pub fn loading(k: &Kit, key: &str, what: &str) -> El {
    row()
        .w_full()
        .gap(12.0)
        .px(24.0)
        .py(32.0)
        .center_y()
        .justify_center()
        .role("status")
        .label(what.to_owned())
        .key(key.to_owned())
        .child(el().w(8.0).h(8.0).fill(soft(k)))
        .child(quiet_words(k, Type::Body, what))
}

/// What a message is about. It sets the edge colour and the word in front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    /// Something to know.
    Note,
    /// Something worked.
    Done,
    /// Something needs care before going on.
    Care,
    /// Something failed.
    Failed,
}

impl Tone {
    fn word(self) -> &'static str {
        match self {
            Tone::Note => "Note",
            Tone::Done => "Done",
            Tone::Care => "Check",
            Tone::Failed => "Problem",
        }
    }

    /// The design system's text colour for this tone on each ground.
    fn color(self, k: &Kit) -> Color {
        let hex = match (self, k.dark) {
            (Tone::Note, _) => return soft(k),
            (Tone::Done, false) => "#146B30",
            (Tone::Done, true) => "#7DDBA0",
            (Tone::Care, false) => "#6B4A1E",
            (Tone::Care, true) => "#E6C27A",
            (Tone::Failed, false) => "#8E241C",
            (Tone::Failed, true) => "#F0A090",
        };
        shell::color(hex)
    }
}

/// A message that stays in the page, beside what it is about. It never covers anything.
/// The tone is said in a word as well as a colour.
pub fn message(k: &Kit, key: &str, tone: Tone, value: &str, action: Option<El>) -> El {
    let mut face = row()
        .w_full()
        .gap(12.0)
        .px(12.0)
        .py(8.0)
        .min_h(CONTROL_H)
        .center_y()
        .fill(wash(k))
        .border_sides([0.0, 0.0, 0.0, 3.0], tone.color(k))
        .role(if tone == Tone::Failed {
            "alert"
        } else {
            "status"
        })
        .label(format!("{}: {value}", tone.word()))
        .key(key.to_owned())
        .child(
            text(tone.word().to_owned())
                .font(shell::small_caps(k, SMALLEST))
                .color(tone.color(k)),
        )
        .child(words(k, Type::Label, value).grow(1.0));
    if let Some(action) = action {
        face = face.child(action);
    }
    face
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn luminance(c: Color) -> f32 {
        let lin = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn grounds() -> [Kit; 2] {
        [shell::paper_kit(), shell::theme()]
    }

    #[test]
    fn every_text_colour_reads_on_its_ground() {
        for k in grounds() {
            let g = ground(&k);
            assert!(contrast(ink(&k), g) >= 7.0, "main text, dark {}", k.dark);
            assert!(contrast(soft(&k), g) >= 4.5, "soft text, dark {}", k.dark);
            assert!(contrast(danger(&k), g) >= 4.5, "danger, dark {}", k.dark);
            for tone in [Tone::Note, Tone::Done, Tone::Care, Tone::Failed] {
                assert!(
                    contrast(tone.color(&k), g) >= 4.5,
                    "{tone:?}, dark {}",
                    k.dark
                );
            }
            // A control's edge is told from its ground at 3 to 1.
            let a = outline_alpha(&k);
            let (i, gr) = (ink(&k), g);
            let mixed = Color {
                r: i.r * a + gr.r * (1.0 - a),
                g: i.g * a + gr.g * (1.0 - a),
                b: i.b * a + gr.b * (1.0 - a),
                ..gr
            };
            assert!(contrast(mixed, g) >= 3.0, "outline, dark {}", k.dark);
            // The switch's chosen cell is the ground's colour on the ink colour.
            assert!(contrast(ground(&k), ink(&k)) >= 7.0);
        }
        // The main button is the same on both grounds.
        assert!(contrast(shell::bone(), shell::brass()) >= 4.5);
    }

    #[test]
    fn no_type_is_smaller_than_thirteen() {
        for size in [
            Type::Title,
            Type::Heading,
            Type::Body,
            Type::Label,
            Type::Fine,
        ] {
            assert!(size.size() >= SMALLEST);
        }
    }

    fn gallery(k: &Kit) -> El {
        let none = |_: &mut Studio| {};
        let pick = |_: &mut Studio, _: &str| {};
        col()
            .w_full()
            .gap(24.0)
            .px(32.0)
            .py(24.0)
            .fill(ground(k))
            .child(words(k, Type::Title, "Shared parts"))
            .child(actions(vec![
                button(k, Rank::Main, "Save", format!("g-main-{}", k.dark), none),
                button(
                    k,
                    Rank::Normal,
                    "Duplicate",
                    format!("g-normal-{}", k.dark),
                    none,
                ),
                button(
                    k,
                    Rank::Quiet,
                    "Cancel",
                    format!("g-quiet-{}", k.dark),
                    none,
                ),
                button(
                    k,
                    Rank::Danger,
                    "Delete",
                    format!("g-danger-{}", k.dark),
                    none,
                ),
                button_gated(
                    k,
                    Rank::Main,
                    "Publish",
                    format!("g-off-{}", k.dark),
                    false,
                    none,
                ),
            ]))
            .child(tabs(
                k,
                &format!("g-tabs-{}", k.dark),
                &[("a", "Overview"), ("b", "Actions"), ("c", "Numbers")],
                "b",
                pick,
            ))
            .child(row().child(switch(
                k,
                &format!("g-sw-{}", k.dark),
                &[("a", "Narrative"), ("b", "Table")],
                "a",
                pick,
            )))
            .child(
                col()
                    .w_full()
                    .child(list_row(
                        k,
                        format!("g-row1-{}", k.dark),
                        "Strike",
                        "Roll to hit, then deal harm",
                        "4 steps",
                        true,
                        none,
                    ))
                    .child(list_row(
                        k,
                        format!("g-row2-{}", k.dark),
                        "Take cover",
                        "",
                        "1 step",
                        false,
                        none,
                    )),
            )
            .child(field(
                k,
                "Name",
                "Players see this on their sheet.",
                Width::Name,
                el().h(CONTROL_H).w_full().border(1.0, outline(k)),
            ))
            .child(message(
                k,
                &format!("g-msg-{}", k.dark),
                Tone::Failed,
                "This step names a number that no longer exists.",
                Some(button(
                    k,
                    Rank::Normal,
                    "Show",
                    format!("g-show-{}", k.dark),
                    none,
                )),
            ))
            .child(message(
                k,
                &format!("g-ok-{}", k.dark),
                Tone::Done,
                "Saved.",
                None,
            ))
            .child(empty(
                k,
                &format!("g-empty-{}", k.dark),
                "No actions yet",
                "An action is something a player can do on their turn.",
                Some(button(
                    k,
                    Rank::Main,
                    "Add an action",
                    format!("g-add-{}", k.dark),
                    none,
                )),
            ))
            .child(loading(
                k,
                &format!("g-load-{}", k.dark),
                "Loading your scenarios",
            ))
    }

    fn both(_: &Studio, _: &mut Cx<Studio>) -> El {
        row()
            .w_full()
            .h_full()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(gallery(&shell::paper_kit())),
            )
            .child(col().grow(1.0).min_w(0.0).child(gallery(&shell::theme())))
    }

    fn runtime() -> Runtime<Studio> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(Studio::sample(), both, (1440.0, 900.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn every_part_lays_out_on_both_grounds() {
        let rt = runtime();
        for dark in [false, true] {
            for key in [
                "g-main", "g-normal", "g-quiet", "g-danger", "g-off", "g-row1", "g-msg", "g-empty",
                "g-load",
            ] {
                let (rect, _) = rt
                    .presented(&format!("{key}-{dark}"))
                    .unwrap_or_else(|| panic!("{key}-{dark} is drawn"));
                assert!(rect[2] > 0.0 && rect[3] > 0.0, "{key}-{dark} has a size");
            }
            for key in ["g-main", "g-normal", "g-quiet", "g-danger", "g-off"] {
                let (rect, _) = rt.presented(&format!("{key}-{dark}")).expect("button");
                assert_eq!(rect[3], CONTROL_H, "{key}-{dark} is the control height");
            }
        }
    }

    /// Draws every part on paper and on ink, side by side.
    /// `cargo test shoot_shared_parts -- --ignored`.
    #[test]
    #[ignore]
    fn shoot_shared_parts() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let mut rt = runtime();
        for font in [
            &include_bytes!("../assets/fonts/IMFeENrm28P.ttf")[..],
            include_bytes!("../assets/fonts/IMFeENsc28P.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Regular.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Medium.ttf"),
        ] {
            rt.add_font(font.to_vec());
        }
        rt.set_font_families("Alegreya", "ui-monospace");
        rt.invalidate();
        for _ in 0..5 {
            rt.frame(1.0 / 30.0);
        }
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, 2880, 1800);
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let rgba = target.read(&gpu.device);
        let dir = std::env::var("ENEDI_TOUR_DIR").unwrap_or_else(|_| "/tmp/tour".into());
        std::fs::create_dir_all(&dir).expect("folder");
        let path = format!("{dir}/shared-parts.png");
        rune::render::write_png(std::path::Path::new(&path), 2880, 1800, &rgba).expect("png");
    }
}
