//! The rules shelf, and one open book: chapters on the left, entries on the right.
//!
//! Chapters, screen layout, and declarative engine configuration are separate workspaces.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant, Field, Kit, Select, SelectAppearance, TextArea, TextInput};

use crate::model::Studio;
use crate::paper;
use crate::pickers;
use crate::shell;

const SETTINGS_TAB: &str = "@screens.settings_tab";
const SETTINGS_TABS: &[&str] = &[
    "Cover",
    "Tabs",
    "Dice",
    "Mechanics",
    "Waiting",
    "Characters",
];

#[path = "rulebook_view.rs"]
mod book_view;
#[path = "card_designer.rs"]
mod card_designer;
#[path = "table_designer.rs"]
mod designer;
#[path = "rules_engine.rs"]
mod engine;
#[path = "kit_detail.rs"]
mod kit_detail;
#[path = "rules_kit.rs"]
mod kit_view;
#[path = "rules_world.rs"]
mod world_view;

pub fn panes(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    if s.book.is_some() && s.engine {
        (
            contents(s, k, layer),
            engine::workspace(s, k),
            engine::inspector(s, k),
        )
    } else if s.book.is_some() && s.screens {
        let workspace = match s.open_book_doc() {
            Some(book) if settings_tab(s) == "Characters" => {
                crate::chargen::library_screen(s, k, layer, book)
            }
            _ => designer::workspace(s, k),
        };
        // Settings (Cover, Tabs, Dice, and the rest) is the inspector until the author
        // asks for the block list. An empty side is that settings inspector.
        let inspector = if settings_tab(s) == "Characters" {
            character_side(s, k)
        } else if s
            .drafts
            .get("@table.side")
            .is_some_and(|edit| edit.text == "canvas")
        {
            table_side(s, k)
        } else {
            screen_settings(s, k, layer)
        };
        (contents(s, k, layer), workspace, inspector)
    } else if s.book.is_some() && s.world {
        (
            contents(s, k, layer),
            world_view::workspace(s, k, layer),
            world_view::inspector(s, k),
        )
    } else if s.book.is_some() && s.kit {
        let workspace = if s
            .drafts
            .get("@kit.face")
            .is_some_and(|edit| edit.text == "open")
        {
            card_designer::workspace(s, k, layer)
        } else {
            kit_detail::workspace(s, k)
        };
        (
            contents(s, k, layer),
            workspace,
            kit_view::inspector(s, k, layer),
        )
    } else if s.book.is_some() && s.design_tool() == Some(crate::model::DesignTool::Overview) {
        (contents(s, k, layer), overview(s, k), col().w(0.0))
    } else if s.book.is_some() && s.design_tool() == Some(crate::model::DesignTool::Scenario) {
        (
            contents(s, k, layer),
            scenario_page(s, k),
            scenario_note(s, k),
        )
    } else if s.book.is_some() && s.design_tool() == Some(crate::model::DesignTool::Review) {
        (contents(s, k, layer), review_page(s, k), review_note(s, k))
    } else if s.book.is_some() && s.design_tool() == Some(crate::model::DesignTool::GmDesk) {
        (col().w(0.0), gm_desk_page(s, k), gm_desk_note(s, k))
    } else if s.book.is_some() {
        (
            contents(s, k, layer),
            book_view::workspace(s, k),
            book_view::entry_inspector(s, k, layer),
        )
    } else if s.rules_mine {
        (col().w(0.0), shelf(s, k), col().w(0.0))
    } else {
        (col().w(0.0), shelf(s, k), shop_detail(s, k))
    }
}

fn contents(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut column = col()
        .w(200.0)
        .min_w(200.0)
        .gap(2.0)
        .padding(8.0)
        .pl(shell::PAGE_INSET);
    // A ruleset-nav page is open. The sidebar is the navigation, so no second rail sits
    // beside it: Kit keeps its list of kinds and every other page uses the full width.
    if s.design_tool().is_some() {
        if s.kit {
            return column.child(kit_view::kinds_rail(s, k, layer));
        }
        return col().w(0.0).min_w(0.0);
    }
    if let Some(book) = s.open_book_doc() {
        for chapter in &book.chapters {
            let id = chapter.id.clone();
            let on = s.chapter == chapter.id;
            column = column.child(chapter_row(
                k,
                &chapter.title,
                &format!("chapter-{}", chapter.id),
                on,
                move |s, _| s.open_chapter(&id),
            ));
        }
        column = column
            .child(crate::checks::guide(s, k))
            .child(crate::checks::rail(s, k));
    }
    column
}

fn chapter_row(
    k: &Kit,
    label: &str,
    key: &str,
    selected: bool,
    on_select: impl Fn(&mut Studio, &mut rune::Tx) + 'static,
) -> El {
    SidebarRow::new(label)
        .selected(selected)
        .on_select(on_select)
        .build(k)
        .key(key)
}

fn shop_detail(s: &Studio, k: &Kit) -> El {
    if let Some(community) = crate::community::panel(s, k, "ruleset") {
        return community.w(280.0);
    }
    let mut column = col()
        .key("shop-rules-inspector")
        .w(280.0)
        .padding(16.0)
        .gap(12.0);
    let Some(pick) = s.shop_pick.as_deref() else {
        return column.child(shell::prose(
            k,
            "Pick a ruleset to see what it runs, whether it is in your library, and add it to your cart.",
        ));
    };
    let Some(book_id) = pick.strip_prefix("ruleset:") else {
        return column.child(shell::prose(k, "Pick a ruleset from the shelf."));
    };
    let Some(book) = s.books.iter().find(|book| book.id == book_id) else {
        // Shelf demos that are not acquired yet (Exchange-style listings).
        if book_id == "card-struggle" {
            let cart_id = pick.to_string();
            let in_cart = s.shop_cart_has(&cart_id);
            let buy_id = book_id.to_string();
            return column
                .child(shell::stack_title(k, "Card struggle"))
                .child(shell::kicker(k, "Ruleset"))
                .child(shell::prose(k, "Icons on cards, spent in a struggle."))
                .child(shell::shop_credit_pills(k, &crate::model::Credits::enedi()))
                .child(shell::shop_library_line(k, false))
                .child(shell::shop_purchase_actions(
                    k,
                    false,
                    in_cart,
                    "card-struggle",
                    "Card struggle",
                    &cart_id,
                    move |s| s.buy_shop_ruleset(&buy_id),
                ));
        }
        return column.child(shell::prose(k, "That ruleset is not available."));
    };
    let shown = s.listed_ruleset(book);
    let owned = true; // Catalog entries already live in this window's books.
    let cart_id = pick.to_string();
    let in_cart = s.shop_cart_has(&cart_id);
    let open_id = book.id.clone();
    let buy_id = book.id.clone();
    column = column
        .child(shell::stack_title(k, &shown.title))
        .child(shell::kicker(k, &shown.system))
        .child(shell::prose(
            k,
            if shown.description.trim().is_empty() {
                engine::runtime_label(book)
            } else {
                shown.description.trim()
            },
        ))
        .child(shell::prose(k, engine::runtime_label(book)))
        .child(shell::shop_credit_pills(k, &shown.credit))
        .children(crate::community::catalog_price(s, k, &shown))
        .child(shell::shop_library_line(k, owned))
        .child(shell::shop_purchase_actions(
            k,
            owned,
            in_cart,
            &book.id,
            &shown.title,
            &cart_id,
            move |s| s.buy_shop_ruleset(&buy_id),
        ));
    if owned {
        let key_id = open_id.clone();
        column = column.child(
            Button::new("Open in Rulesets")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    s.show_my_rules();
                    s.open_rules_book(&open_id);
                })
                .build(k)
                .key(format!("shop-open-{key_id}")),
        );
    }
    let status = s.page_status();
    if !status.is_empty() {
        column = column.child(
            text(status.to_string())
                .font(k.ty.small)
                .color(shell::status_color(status))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("shop-rules-status"),
        );
    }
    column
}

fn shelf(s: &Studio, k: &Kit) -> El {
    let paper_kit = shell::paper_kit();
    let k = if s.rules_mine { &paper_kit } else { k };
    let books = s.books.iter().filter(|book| {
        let held = s.book_archived(&book.id);
        held == s.archived_view
            && (s.rules_mine
                || s.in_shop_ruleset(book)
                || (s.archived_view && s.catalog_ruleset(book)))
    });
    let mut cards = Vec::new();
    let mut shipped = Vec::new();
    if let Some(struggle) = s
        .shop_card_struggle()
        .filter(|_| !s.rules_mine && !s.archived_view)
    {
        let owned = s.books.iter().any(|book| book.id == "card-struggle");
        let foot = if owned { "Written only" } else { "For sale" };
        cards.push(
            shell::cover(
                k,
                &struggle.title,
                foot,
                s.shop_pick.as_deref() == Some("ruleset:card-struggle"),
            )
            .on_press(|s: &mut Studio| s.pick_shop_ruleset("card-struggle"))
            .role("button")
            .focusable(true)
            .press_on_return()
            .key("book-card-struggle"),
        );
    }
    for book in books {
        let family = s.family_name(&book.family);
        let state = engine::runtime_label(book);
        let foot =
            match crate::community::store_foot(s, "ruleset", &book.id).filter(|_| s.rules_mine) {
                Some(status) => format!("{family} · {status}"),
                None => format!("{family} · {state}"),
            };
        let id = book.id.clone();
        let pick = format!("ruleset:{id}");
        let on = if s.rules_mine {
            s.book.as_deref() == Some(book.id.as_str())
        } else {
            s.shop_pick.as_deref() == Some(pick.as_str())
        };
        let archived = s.book_archived(&book.id);
        let restore_id = id.clone();
        let delete_id = id.clone();
        let pending = format!("book:{id}");
        let mine = s.rules_mine;
        let own_art = || crate::pictures::open_book_cover(&book.art, &book.id);
        // Your own shelf names a ruleset the way its own pages do.
        let (title, art) = if mine {
            (book.name.clone(), own_art())
        } else {
            let shown = s.listed_ruleset(book);
            let art = shown.art(shell::COVER_CARD_W, own_art);
            (shown.title, art)
        };
        let mut card = col().w(shell::COVER_CARD_W).gap(8.0).child(
            shell::cover_with_art(k, &title, &foot, on, art.as_ref())
                .on_press(move |s: &mut Studio| {
                    if mine {
                        s.open_ruleset(&id);
                    } else {
                        s.pick_shop_ruleset(&id);
                    }
                })
                .role("button")
                .focusable(true)
                .press_on_return()
                .key(format!("book-{}", book.id)),
        );
        // Archive and delete belong on your own shelf, not the Shop; and not while
        // a Design tool is only asking which ruleset to open.
        if s.rules_mine && s.design_pick.is_none() {
            let files = shell::file_actions(
                k,
                s,
                &book.name,
                archived,
                format!("archive-book-{}", book.id),
                format!("delete-book-{}", book.id),
                &pending,
                move |s| s.archive_book(&restore_id),
                move |s| s.delete_book(&delete_id),
            );
            card = card.child(if book.built_in {
                files
            } else {
                let submit_id = book.id.clone();
                row()
                    .gap(6.0)
                    .child(shell::icon_action(
                        k,
                        &crate::icons::CREST,
                        "Submit to the Shop",
                        format!("submit-ruleset-{}", book.id),
                        move |s: &mut Studio| s.open_submit_ruleset(&submit_id),
                    ))
                    .child(files)
            });
        }
        if mine && book.built_in {
            shipped.push(card);
        } else {
            cards.push(card);
        }
    }
    if s.rules_mine {
        return my_shelf(s, k, cards, shipped);
    }
    let mut page = col()
        .w_full()
        .padding(16.0)
        .pb(32.0)
        .pl(shell::PAGE_INSET)
        .gap(16.0);
    page = page
        .child(shell::shop_sections(s, k))
        .child(shell::cover_rows(s, cards));
    if !s.archived_view {
        page = page.child(crate::community::shelf(s, k, "ruleset"));
    }
    shell::scrolling(page.child(status(s, k)))
}

/// Your rulesets, then the ones Enedi ships.
fn my_shelf(s: &Studio, k: &Kit, mut yours: Vec<El>, shipped: Vec<El>) -> El {
    let mut page = col()
        .key("my-rulesets")
        .w_full()
        .min_w(0.0)
        .px(34.0)
        .pt(26.0)
        .pb(48.0)
        .gap(18.0);
    if let Some(tool) = s.design_pick {
        page = page.child(paper::lead(k, tool.pick_line()));
    }
    if s.archived_view {
        yours.extend(shipped);
        page = page
            .child(paper::section_title(k, "Archived"))
            .child(if yours.is_empty() {
                paper::support(k, "Nothing is archived.")
            } else {
                shell::cover_rows(s, yours)
            });
    } else {
        yours.push(new_ruleset_tile(k));
        page = page
            .child(paper::section_title(k, "Yours"))
            .child(shell::cover_rows(s, yours));
        if !shipped.is_empty() {
            page = page
                .child(paper::section_title(k, "Shipped with Enedi").pt(14.0))
                .child(paper::support(
                    k,
                    if s.catalog_owner() {
                        "You own these. Open one to edit it."
                    } else {
                        "Open one to read how it works. Make a copy to change it."
                    },
                ))
                .child(shell::cover_rows(s, shipped));
        }
    }
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(paper::paper())
        .child(shell::scrolling(page.child(status(s, k))))
}

/// The last place on your own shelf starts another ruleset.
fn new_ruleset_tile(k: &Kit) -> El {
    col()
        .w(shell::COVER_CARD_W)
        .h(shell::COVER_CARD_H)
        .center()
        .gap(6.0)
        .radius(2.0)
        .border(1.0, paper::ink().alpha(0.32))
        .hover_fill(shell::color("#FBF3E4"))
        .child(
            text("+".to_owned())
                .font(shell::serif(k, 40.0))
                .color(shell::brass())
                .a11y_hidden(),
        )
        .child(
            text("New ruleset".to_owned())
                .font(shell::serif(k, 19.0))
                .color(paper::ink())
                .selection_enabled(false),
        )
        .role("button")
        .label("New ruleset")
        .focusable(true)
        .press_on_return()
        .on_press(|s: &mut Studio| s.ask_new_ruleset())
        .key("new-ruleset-tile")
}

/// The ruleset map: what it runs, the counts, and the scenario that uses it.
fn overview(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let Some(book) = s.open_book_doc() else {
        return shell::prose(k, "Open a ruleset.");
    };
    let rows = crate::procedure_ui::rows(s);
    let index = s.rules_index();
    let compiled = crate::compiler_status::view(s);
    let (procedures, runnable) = if let crate::compiler_status::CompilerView::Ready {
        procedures,
        actions,
        ..
    } = &compiled
    {
        (*procedures, actions.len())
    } else {
        (
            index.as_ref().map(|row| row.procedures).unwrap_or(0),
            rows.iter()
                .filter(|row| crate::procedure_ui::is_runnable(row))
                .count(),
        )
    };
    let characters = index.as_ref().map(|row| row.characters).unwrap_or(0);
    let places = book
        .world
        .get("places")
        .and_then(|value| value.as_object())
        .map(|map| map.len())
        .filter(|count| *count > 0)
        .unwrap_or(index.as_ref().map(|row| row.world).unwrap_or(0));
    let mut body = col().w_full().min_w(0.0).gap(14.0).key("overview-map");
    body = body.child(crate::compiler_status::notice(s, k, "overview"));
    // A link to a value that is gone comes first. Otherwise the list of readers closes the page.
    let broken = crate::procedure_ui::author::has_broken_links(s);
    if broken {
        body = body.child(crate::procedure_ui::author::binding_report(
            s, k, "overview",
        ));
    }
    let mut named = row().w_full().gap(12.0).items_end();
    named = if s.book_editable() {
        named.child(
            crate::pickers::text_line(
                k,
                s,
                "overview-ruleset-name",
                "Ruleset name",
                |studio, name| {
                    studio.set_book_name(name);
                },
            )
            .grow(1.0)
            .min_w(0.0),
        )
    } else {
        named.child(rune::el().grow(1.0))
    };
    body = body.child(named.child(paper::command(
        k,
        "Export draft",
        "overview-export",
        false,
        false,
        export_draft,
    )));
    let (book_chapter, book_entry, book_title) = current_book_line(s);
    body = body.child(paper::entry(
        k,
        "overview-book".into(),
        "B",
        "Author in the Book",
        &book_title,
        "",
        false,
        move |studio| {
            crate::find::remember(studio);
            studio.show_book_nav();
            if !book_chapter.is_empty() {
                studio.open_chapter(&book_chapter);
                studio.select_entry(&book_entry);
            }
        },
    ));
    let mut workspace = row().w_full().gap(8.0).center_y();
    workspace = workspace.child(paper::label(k, "Authoring workspace").grow(1.0));
    if s.book_editable() {
        workspace = workspace.child(paper::command(
            k,
            "+ Procedure",
            "overview-new-action",
            true,
            false,
            |studio| {
                studio.show_engine_procedures();
                crate::procedure_ui::add_procedure(studio);
            },
        ));
    }
    body = body.child(workspace);
    // The workbench summary is four figures: procedures, runnable ones, characters, places.
    let mut figures = Vec::new();
    if procedures > 0 {
        figures.push(
            paper::Figure::new("procedures", procedures, "Procedures").opens(|studio| {
                crate::find::remember(studio);
                studio.show_engine_procedures();
            }),
        );
        figures.push(
            paper::Figure::new("operations", runnable, "With operations").opens(|studio| {
                crate::find::remember(studio);
                studio.show_engine_procedures();
            }),
        );
        figures.push(
            paper::Figure::new("characters", characters, "Characters").opens(|studio| {
                crate::find::remember(studio);
                studio.show_characters();
            }),
        );
        figures.push(
            paper::Figure::new("places", places, "Places").opens(|studio| {
                crate::find::remember(studio);
                studio.show_world();
            }),
        );
    }
    if !figures.is_empty() {
        body = body.child(paper::summary(k, figures));
    }
    if let Some(first) = rows.first() {
        let id = first
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let steps_id = id.clone();
        body = body
            .child(paper::label(k, "Start here"))
            .child(paper::entry(
                k,
                "overview-start-steps".into(),
                "1",
                "Edit a procedure",
                "Change an operation, follow an input and try the outcome.",
                "Engine",
                false,
                move |studio| {
                    crate::find::remember(studio);
                    studio.open_named_procedure(&steps_id);
                },
            ));
        body = workspace_links(s, k, body);
    } else if s.compiles_from_rules() {
        body = body
            .child(paper::label(k, "Start here"))
            .child(paper::entry(
                k,
                "overview-start-action".into(),
                "1",
                "Create action",
                "A procedure is what the game does. Start with a check.",
                "Engine",
                false,
                |studio| {
                    crate::find::remember(studio);
                    studio.show_engine_procedures();
                },
            ))
            .child(paper::entry(
                k,
                "overview-start-object".into(),
                "2",
                "Define an object",
                "An object is something a procedure can spend, move, or read.",
                "Kit",
                false,
                |studio| {
                    crate::find::remember(studio);
                    studio.show_kit();
                },
            ))
            .child(paper::entry(
                k,
                "overview-start-test".into(),
                "3",
                "Add a test",
                "Play the action and see what the plan does.",
                "Try it",
                false,
                |studio| {
                    crate::find::remember(studio);
                    studio.show_try_it();
                },
            ));
    } else {
        body = body
            .child(paper::label(k, "Start here"))
            .child(paper::entry(
                k,
                "overview-start-action".into(),
                "1",
                "Create an action",
                "A procedure is what the game does. Start with a check.",
                "Engine",
                false,
                |studio| studio.show_engine_procedures(),
            ))
            .child(paper::entry(
                k,
                "overview-start-character".into(),
                "2",
                "Define a character",
                "The sheet decides what a roll can read.",
                "Characters",
                false,
                |studio| studio.show_characters(),
            ));
    }

    if !broken {
        body = body
            .child(paper::section_title(k, "What each value feeds").pt(14.0))
            .child(crate::procedure_ui::author::binding_report(
                s, k, "overview",
            ));
    }
    paper::page(k, "overview-scroll", "Ruleset / Overview", &book.name, body)
}

fn current_book_line(s: &Studio) -> (String, String, String) {
    let Some(book) = s.open_book_doc() else {
        return (String::new(), String::new(), "Add your first rule".into());
    };
    if let crate::model::Selection::Entry { chapter, id, .. } = &s.selection {
        if let Some(found) = book.chapters.iter().find(|row| &row.id == chapter) {
            if let Some(entry) = found.entries.iter().find(|entry| &entry.id == id) {
                let title = entry.display_title().trim();
                if !title.is_empty() {
                    return (found.id.clone(), entry.id.clone(), title.to_string());
                }
            }
        }
    }
    for chapter in &book.chapters {
        if let Some(entry) = chapter
            .entries
            .iter()
            .find(|entry| !entry.display_title().trim().is_empty())
        {
            return (
                chapter.id.clone(),
                entry.id.clone(),
                entry.display_title().trim().to_string(),
            );
        }
    }
    (String::new(), String::new(), "Add your first rule".into())
}

/// The mockup's start list under the first action.
fn workspace_links(s: &Studio, k: &Kit, mut body: El) -> El {
    body = body
        .child(paper::entry(
            k,
            "overview-start-values".into(),
            "2",
            "Follow an Engine value",
            "Edit a shared definition and open its consuming step.",
            "",
            false,
            |studio| {
                crate::find::remember(studio);
                studio.show_engine_values();
            },
        ))
        .child(paper::entry(
            k,
            "overview-start-sheet".into(),
            "3",
            "Build the sheet",
            "Change the dice, track limits and proficiency.",
            "",
            false,
            |studio| {
                crate::find::remember(studio);
                studio.show_characters();
            },
        ))
        .child(paper::entry(
            k,
            "overview-start-instrument".into(),
            "4",
            "Create an instrument",
            "Give a card, die or token a role in a procedure.",
            "",
            false,
            |studio| {
                crate::find::remember(studio);
                studio.show_kit();
            },
        ));
    if !s.compiles_from_rules() {
        body = body.child(paper::entry(
            k,
            "overview-start-desk".into(),
            "5",
            "Try the unplanned approach",
            "Take Alice's request at the Slipway without editing the scene.",
            "",
            false,
            |studio| {
                crate::find::remember(studio);
                studio.show_desk(crate::model::DeskFace::Gm);
            },
        ));
    }
    if !(s.compiles_from_rules() && crate::procedure_ui::rows(s).is_empty()) {
        body = body.child(paper::entry(
            k,
            "overview-review".into(),
            "6",
            "Review the draft",
            "Check references, procedure order and protected results.",
            "",
            false,
            |studio| {
                crate::find::remember(studio);
                studio.show_rules_review();
            },
        ));
    }
    body
}

fn inspector_field(k: &Kit, label: &str, value: &str) -> El {
    row()
        .w_full()
        .center_y()
        .gap(12.0)
        .child(
            text(label.to_owned())
                .font(shell::sans(k, 15.0))
                .color(shell::muted())
                .grow(1.0),
        )
        .child(
            text(value.to_owned())
                .font(shell::sans(k, 15.0))
                .color(shell::bone())
                .shrink(),
        )
}

fn export_draft(s: &mut Studio) {
    let Some(book) = s.open_book_doc().cloned() else {
        return;
    };
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let path = format!("{home}/Downloads/{}-draft.json", book.id);
    match serde_json::to_string_pretty(&book) {
        Ok(body) => match std::fs::write(&path, body) {
            Ok(()) => s.status = format!("Draft exported to {path}"),
            Err(error) => s.status = format!("Export failed: {error}"),
        },
        Err(error) => s.status = error.to_string(),
    }
}

fn gm_desk_page(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let book_id = s.book.clone().unwrap_or_default();
    let rows: Vec<(String, String)> = s
        .scenarios
        .iter()
        .filter(|scene| scene.ruleset == book_id)
        .map(|scene| (scene.id.clone(), scene.title.clone()))
        .collect();
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .key("gm-desk-page")
        .child(paper::lead(
            k,
            "A live desk commits rulings. Until a table is running, choose the scene you will open.",
        ));
    if rows.is_empty() {
        body = body.child(shell::prose(
            k,
            "This ruleset has no scenario yet. Add one from Scenario, then open the desk.",
        ));
    }
    for (at, (id, title)) in rows.iter().enumerate() {
        let open = id.clone();
        body = body.child(paper::entry(
            k,
            format!("gm-scene-{id}"),
            &format!("{}", at + 1),
            title,
            "Open this scene on the board.",
            "Scene",
            false,
            move |studio| studio.open_scenario_board(&open),
        ));
    }
    body = body.child(paper::command(
        k,
        "Open the live desk",
        "gm-open-live",
        true,
        false,
        |studio| {
            studio.play_table();
            studio.show_desk(crate::model::DeskFace::Gm);
        },
    ));
    let title = rows
        .first()
        .map(|(_, title)| title.clone())
        .unwrap_or_else(|| "GM desk".into());
    let tabs = paper::underline_tabs(
        k,
        "gm-tab",
        &[
            ("procedures", "Procedures"),
            ("gm", "GM-01"),
            ("ta", "TA-01"),
            ("cases", "Saved cases"),
        ],
        gm_tab(s),
        |studio, id| {
            studio.draft_mut("@gm.page").text = id.to_string();
        },
    );
    let body = match gm_tab(s) {
        "procedures" => body.child(paper::command(
            k,
            "Open procedures",
            "gm-open-procedures",
            false,
            false,
            |studio| {
                studio.show_engine_procedures();
            },
        )),
        "ta" => col()
            .w_full()
            .gap(12.0)
            .key("gm-desk-page")
            .child(paper::lead(
                k,
                "Rehearse one procedure before it reaches the table.",
            ))
            .child(paper::command(
                k,
                "Open Try It",
                "gm-open-try",
                true,
                false,
                |studio| studio.show_try_it(),
            )),
        "cases" => body,
        _ => body,
    };
    paper::page(
        k,
        "gm-desk-scroll",
        "GM Desk / Scene",
        &title,
        col().w_full().gap(12.0).child(tabs).child(body),
    )
}

fn gm_desk_note(s: &Studio, k: &Kit) -> El {
    let book_id = s.book.clone().unwrap_or_default();
    let count = s
        .scenarios
        .iter()
        .filter(|scene| scene.ruleset == book_id)
        .count();
    let live = s.desk.is_some();
    col()
        .key("gm-desk-note")
        .w_full()
        .min_w(0.0)
        .padding(18.0)
        .gap(12.0)
        .child(shell::kicker(k, "Rehearsal"))
        .child(paper::side_title(k, "Live terms"))
        .child(inspector_field(k, "Scenes", &count.to_string()))
        .child(inspector_field(
            k,
            "Table",
            if live { "Live" } else { "Not running" },
        ))
        .child(shell::prose(
            k,
            "A ruling is a host command. Undo in the editor does not reverse a committed table.",
        ))
}

fn gm_tab(s: &Studio) -> &'static str {
    match s
        .drafts
        .get("@gm.page")
        .map(|edit| edit.text.as_str())
        .unwrap_or("")
    {
        "procedures" => "procedures",
        "ta" => "ta",
        "cases" => "cases",
        _ => "gm",
    }
}

fn scenario_tab(s: &Studio) -> &'static str {
    match s
        .drafts
        .get("@scenario.page")
        .map(|edit| edit.text.as_str())
        .unwrap_or("")
    {
        "feature" => "feature",
        "template" => "template",
        "results" => "results",
        _ => "interactions",
    }
}

fn review_tab(s: &Studio) -> &'static str {
    match s
        .drafts
        .get("@review.page")
        .map(|edit| edit.text.as_str())
        .unwrap_or("")
    {
        "cases" => "cases",
        "reference" => "reference",
        _ => "issues",
    }
}

fn scenario_page(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let book_id = s.book.clone().unwrap_or_default();
    let rows: Vec<(String, String)> = s
        .scenarios
        .iter()
        .filter(|scene| scene.ruleset == book_id)
        .map(|scene| (scene.id.clone(), scene.title.clone()))
        .collect();
    let title = rows
        .first()
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| "Scenario".into());
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .key("rules-scenarios")
        .child(paper::lead(k, "These scenarios run on this ruleset."));
    if rows.is_empty() {
        body = body.child(shell::prose(
            k,
            "None yet. A scenario is a place, a cast, and a reason to use the procedures.",
        ));
    }
    if s.book_editable() {
        body = body.child(paper::command(
            k,
            "New scenario",
            "rules-scenario-new",
            true,
            false,
            |studio| {
                studio.new_scenario();
            },
        ));
    }
    for (at, (id, title)) in rows.iter().enumerate() {
        let open = id.clone();
        body = body.child(paper::entry(
            k,
            format!("rules-scenario-{id}"),
            &format!("{}", at + 1),
            &title,
            "Open the board for this scenario.",
            "Board",
            false,
            move |studio| studio.open_scenario_board(&open),
        ));
    }
    let tabs = paper::underline_tabs(
        k,
        "scenario-tab",
        &[
            ("feature", "Feature"),
            ("interactions", "Interactions"),
            ("template", "Template"),
            ("results", "Protected results"),
        ],
        scenario_tab(s),
        |studio, id| {
            studio.draft_mut("@scenario.page").text = id.to_string();
        },
    );
    let body = match scenario_tab(s) {
        "feature" => col()
            .w_full()
            .gap(12.0)
            .key("rules-scenarios")
            .child(paper::lead(k, "The feature the table is built around. Interactions lists every scenario on this ruleset.")),
        "template" => col()
            .w_full()
            .gap(12.0)
            .key("rules-scenarios")
            .child(paper::lead(k, "A scenario is a place, a cast, and a reason to use the procedures.")),
        "results" => col()
            .w_full()
            .gap(12.0)
            .key("rules-scenarios")
            .child(paper::lead(k, "Protected results stay with the ruleset. Review lists what is still open."))
            .child(paper::command(k, "Open Review", "scenario-open-review", false, false, |studio| {
                studio.show_design(crate::model::DesignTool::Review);
            })),
        _ => body,
    };
    paper::page(
        k,
        "scenario-scroll",
        "Scenario / The Slipway",
        &title,
        col().w_full().gap(12.0).child(tabs).child(body),
    )
}

fn review_page(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let name = s
        .open_book_doc()
        .map(|book| book.name.clone())
        .unwrap_or_default();
    let issues = col()
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .key("rules-review")
        .child(paper::label(k, "Coverage"))
        .child(crate::checks::guide(s, k))
        .child(crate::checks::rail(s, k));
    let cases = col()
        .w_full()
        .gap(12.0)
        .key("rules-review")
        .child(paper::label(k, "Cases"))
        .child(paper::lead(
            k,
            "Runnable procedures are the cases this ruleset can rehearse.",
        ))
        .child(paper::command(
            k,
            "Open Try It",
            "review-open-try",
            true,
            false,
            |studio| studio.show_try_it(),
        ));
    let reference = col()
        .w_full()
        .gap(12.0)
        .key("rules-review")
        .child(paper::label(k, "Reference"))
        .child(paper::lead(
            k,
            &format!("{name} is the source this review reads."),
        ))
        .child(paper::command(
            k,
            "Open the Book",
            "review-open-book",
            false,
            false,
            |studio| {
                studio.show_book_nav();
            },
        ));
    let tabs = paper::underline_tabs(
        k,
        "review-tab",
        &[
            ("issues", "Issues"),
            ("cases", "Cases"),
            ("reference", "Reference"),
        ],
        review_tab(s),
        |studio, id| {
            studio.draft_mut("@review.page").text = id.to_string();
        },
    );
    let body = match review_tab(s) {
        "cases" => cases,
        "reference" => reference,
        _ => issues,
    };
    paper::page(
        k,
        "review-scroll",
        &format!("Verification / {name}"),
        "Review",
        col().w_full().gap(12.0).child(tabs).child(body),
    )
}

fn scenario_note(s: &Studio, k: &Kit) -> El {
    let book_id = s.book.clone().unwrap_or_default();
    let count = s
        .scenarios
        .iter()
        .filter(|scene| scene.ruleset == book_id)
        .count();
    let start = s
        .open_book_doc()
        .and_then(|book| book.world.get("starting_location"))
        .and_then(|value| value.as_str())
        .unwrap_or("None");
    col()
        .key("rules-scenario-note")
        .w_full()
        .min_w(0.0)
        .padding(18.0)
        .gap(12.0)
        .child(shell::kicker(k, "GM discretion"))
        .child(paper::side_title(k, "Authority"))
        .child(inspector_field(k, "Scenarios", &count.to_string()))
        .child(inspector_field(k, "ID", start))
        .child(paper::side_button(
            k,
            "Browse places",
            "scenario-open-world",
            false,
            |studio| {
                studio.show_world();
            },
        ))
}

fn review_note(s: &Studio, k: &Kit) -> El {
    let checks = s.ruleset_checks();
    let issues = checks
        .iter()
        .filter(|row| row.level != crate::checks::Level::Ok)
        .count();
    let cases = crate::procedure_ui::rows(s)
        .iter()
        .filter(|row| {
            row.get("steps")
                .and_then(|value| value.as_array())
                .is_some_and(|steps| !steps.is_empty())
        })
        .count();
    let mut note = col()
        .key("rules-review-note")
        .w_full()
        .min_w(0.0)
        .padding(18.0)
        .gap(12.0)
        .child(shell::kicker(k, "Project"))
        .child(paper::side_title(k, "Draft checks"))
        .child(inspector_field(k, "Issues", &issues.to_string()))
        .child(inspector_field(k, "Test cases", &cases.to_string()))
        .child(inspector_field(
            k,
            "Local status",
            if s.dirty { "Unsaved copy" } else { "Saved" },
        ));
    for (index, row) in checks
        .into_iter()
        .filter(|row| row.level != crate::checks::Level::Ok)
        .enumerate()
    {
        let tool = row.fix;
        note = note.child(paper::side_button(
            k,
            &row.text,
            format!("review-issue-{index}"),
            false,
            move |studio| {
                if let Some(tool) = tool {
                    studio.show_design(tool);
                }
            },
        ));
    }
    if s.book_editable() {
        note = note.child(paper::command(
            k,
            "Save checkpoint",
            "review-save",
            true,
            true,
            |studio| studio.save(),
        ));
    }
    note.child(paper::side_button(
        k,
        "Export draft",
        "review-export",
        false,
        export_draft,
    ))
    .child(shell::prose(
        k,
        "A draft may contain unresolved links. Review the checks again after changing a procedure.",
    ))
}

/// The form for a new ruleset: a name, and what it starts from.
/// The New ruleset question: a name, and what to start from.
pub fn new_ruleset(s: &Studio, window: (f32, f32)) -> Option<El> {
    if !s.asks_new_ruleset() {
        return None;
    }
    let k = &shell::paper_kit();
    let pick = |id: &str, name: &str, says: &str| {
        let on = s.draft_family == id;
        let chosen = id.to_string();
        let mut words = col().grow(1.0).min_w(0.0).gap(1.0).child(
            text(name.to_string())
                .font(shell::serif(k, 19.0))
                .color(paper::ink())
                .wrap()
                .min_w(0.0),
        );
        if !says.trim().is_empty() {
            words = words.child(
                text(says.trim().to_string())
                    .font(shell::sans(k, 14.0))
                    .color(paper::soft())
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        }
        let mut dot = rune::el()
            .size(16.0, 16.0)
            .shrink()
            .radius(8.0)
            .border(1.0, if on { shell::brass() } else { paper::soft() })
            .center();
        if on {
            dot = dot.child(rune::el().size(8.0, 8.0).radius(4.0).fill(shell::brass()));
        }
        row()
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .center_y()
            .px(12.0)
            .py(9.0)
            .radius(2.0)
            .border(
                1.0,
                if on {
                    shell::brass()
                } else {
                    paper::ink().alpha(0.16)
                },
            )
            .hover_fill(shell::color("#FBF3E4"))
            .child(dot)
            .child(words)
            .role("radio")
            .label(name.to_string())
            .checked(on)
            .focusable(true)
            .press_on_return()
            .on_press(move |s: &mut Studio| s.draft_family = chosen.clone())
            .key(format!("start-from-{id}"))
    };
    let mut starts = col().gap(6.0).w_full().min_w(0.0).key("start-from");
    starts = starts.child(pick(
        "blank",
        "An empty book",
        "You write every rule, value and action.",
    ));
    for book in s.starting_books() {
        // An empty book's line would say that nothing is written yet.
        let says = if book.family == "blank" {
            ""
        } else {
            &book.says
        };
        starts = starts.child(pick(&book.id, &book.name, says));
    }
    let mut body = col()
        .key("new-ruleset")
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .child(paper::support(
            k,
            "Start from an empty book, or from a game that already plays. You get your own copy and can change every rule in it.",
        ))
        .child(
            Field::new()
                .label("Name")
                .control(
                    TextInput::new(&s.draft_name)
                        .label("Name")
                        .placeholder("e.g. Lantern Watch")
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.draft_name)
                        .build(k),
                )
                .build(k),
        );
    let problem = s.page_status();
    if !problem.is_empty() {
        body = body.child(
            text(problem.to_string())
                .font(shell::sans(k, 15.0))
                .color(shell::brass())
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("new-ruleset-problem"),
        );
    }
    body = body.child(paper::label(k, "Start from")).child(starts);
    let footer = row()
        .gap(8.0)
        .child(paper::command(
            k,
            "Cancel",
            "new-ruleset-cancel",
            false,
            false,
            |s| s.new_ruleset = false,
        ))
        .child(paper::command(
            k,
            "Create",
            "write-ruleset",
            true,
            false,
            |s| s.write_ruleset(),
        ));
    Some(shell::dialog(
        "new-ruleset-dialog",
        "New ruleset",
        window,
        body,
        footer,
        |s| s.new_ruleset = false,
    ))
}

fn table_shown(s: &Studio, key: &str) -> bool {
    s.drafts
        .get(&format!("@table.show.{key}"))
        .map(|edit| edit.text.as_str())
        != Some("off")
}

fn table_side(s: &Studio, k: &Kit) -> El {
    let preview = if s.designer.face == crate::model::DeskFace::Player {
        "Player"
    } else {
        "GM"
    };
    let mut panel = col()
        .key("table-side")
        .w_full()
        .min_w(0.0)
        .padding(18.0)
        .gap(10.0)
        .child(shell::kicker(k, "Table layout"))
        .child(paper::side_title(k, "Visible panels"));
    for (id, label) in [
        ("name", "Character name"),
        ("tracks", "Balances"),
        ("actions", "Actions"),
        ("scene", "Scenario title"),
        ("trace", "Trace"),
    ] {
        let on = table_shown(s, id);
        panel = panel.child(paper::side_button(
            k,
            label,
            format!("table-show-{id}"),
            on,
            move |studio| {
                let next = if table_shown(studio, id) { "off" } else { "on" };
                studio.draft_mut(&format!("@table.show.{id}")).text = next.into();
            },
        ));
    }
    shell::scrolling(
        panel
            .child(paper::side_button(
                k,
                &format!("Preview as {preview}"),
                "table-preview-as",
                false,
                |studio| {
                    let next = if studio.designer.face == crate::model::DeskFace::Player {
                        crate::model::DeskFace::Gm
                    } else {
                        crate::model::DeskFace::Player
                    };
                    studio.select_screen_face(next);
                },
            ))
            .child(paper::side_button(
                k,
                "Edit the sheet",
                "table-edit-sheet",
                false,
                |studio| {
                    studio.show_characters();
                },
            ))
            .child(paper::side_button(
                k,
                "Table settings",
                "table-open-settings",
                false,
                |studio| {
                    studio.draft_mut("@table.side").text = "settings".into();
                    studio.inspector.set_open(true);
                },
            )),
    )
}

fn character_side(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col()
            .padding(18.0)
            .child(shell::prose(k, "Open a ruleset."));
    };
    let mut people = Vec::new();
    for person in &book.characters {
        let id = person
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let name = person
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or(&id)
            .to_string();
        people.push((id, name, true));
    }
    if let Some(rows) = book
        .character_library
        .get("shipped")
        .and_then(|value| value.as_array())
    {
        for person in rows {
            let id = person
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || people.iter().any(|(have, _, _)| have == &id) {
                continue;
            }
            let name = person
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or(&id)
                .to_string();
            people.push((id, name, false));
        }
    }
    let picked = s
        .drafts
        .get("chargen-library-pick")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let current = people
        .iter()
        .find(|(id, _, _)| id == &picked)
        .or(people.first())
        .cloned();
    let mut panel = col()
        .key("character-side")
        .w_full()
        .min_w(0.0)
        .padding(18.0)
        .gap(10.0)
        .child(shell::kicker(k, "Character sheet"))
        .child(paper::side_title(k, "Proficiency"));
    if let Some((id, name, owned)) = current.clone() {
        panel = panel.child(inspector_field(k, "Character", &name));
        let source = book
            .characters
            .iter()
            .find(|person| person.get("id").and_then(|value| value.as_str()) == Some(id.as_str()))
            .or_else(|| {
                book.character_library
                    .get("shipped")
                    .and_then(|value| value.as_array())
                    .and_then(|rows| {
                        rows.iter().find(|person| {
                            person.get("id").and_then(|value| value.as_str()) == Some(id.as_str())
                        })
                    })
            });
        if let Some(person) = source.and_then(|row| row.as_object()) {
            for (key, value) in person {
                if let Some(amount) = value.as_i64() {
                    panel = panel.child(inspector_field(k, key, &amount.to_string()));
                }
            }
        }
        let use_id = id.clone();
        panel = panel.child(paper::command(
            k,
            "Use in Try It",
            "character-use-try",
            true,
            true,
            move |studio| {
                studio.draft_mut("@try.actor").text = use_id.clone();
                studio.show_try_it();
            },
        ));
        panel = panel.child(paper::side_button(
            k,
            "Edit attributes",
            "character-edit-attributes",
            false,
            |studio| {
                studio.show_engine_values();
            },
        ));
        if owned {
            let copy_id = id.clone();
            let drop_id = id.clone();
            panel = panel
                .child(paper::side_button(
                    k,
                    "Duplicate",
                    "character-duplicate",
                    false,
                    move |studio| {
                        duplicate_person(studio, &copy_id);
                    },
                ))
                .child(paper::side_button(
                    k,
                    "Remove",
                    "character-remove",
                    false,
                    move |studio| {
                        remove_person(studio, &drop_id);
                    },
                ));
        }
    } else {
        panel = panel.child(shell::prose(
            k,
            "Add a character on the sheet. Their starting numbers appear here.",
        ));
    }
    for (id, name, _) in people {
        let on = current.as_ref().is_some_and(|(picked, _, _)| picked == &id);
        panel = panel.child(paper::side_button(
            k,
            &name,
            format!("character-side-{id}"),
            on,
            move |studio| {
                studio.draft_mut("chargen-library-pick").text = id.clone();
            },
        ));
    }
    shell::scrolling(panel)
}

fn duplicate_person(s: &mut Studio, id: &str) {
    let next = format!("{id}-copy");
    let Some(index) = s
        .books
        .iter()
        .position(|book| Some(&book.id) == s.book.as_ref())
    else {
        return;
    };
    let Some(person) = s.books[index]
        .characters
        .iter()
        .find(|person| person.get("id").and_then(|value| value.as_str()) == Some(id))
        .cloned()
    else {
        return;
    };
    let mut copy = person;
    if let Some(object) = copy.as_object_mut() {
        object.insert("id".into(), serde_json::json!(next.clone()));
        if let Some(name) = object.get("name").and_then(|value| value.as_str()) {
            let owned = name.to_string();
            object.insert("name".into(), serde_json::json!(format!("{owned} copy")));
        }
    }
    s.books[index].characters.push(copy);
    s.dirty = true;
    s.draft_mut("chargen-library-pick").text = next;
}

fn remove_person(s: &mut Studio, id: &str) {
    let Some(index) = s
        .books
        .iter()
        .position(|book| Some(&book.id) == s.book.as_ref())
    else {
        return;
    };
    s.books[index]
        .characters
        .retain(|person| person.get("id").and_then(|value| value.as_str()) != Some(id));
    s.dirty = true;
}

fn screen_settings(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(book) = s.open_book_doc() else {
        return col()
            .padding(24.0)
            .child(shell::prose(k, "Open a ruleset."));
    };
    let tab = settings_tab(s);
    let mut page = col()
        .w_full()
        .gap(12.0)
        .pt(6.0)
        .px(16.0)
        .pb(16.0)
        .key(format!("screen-settings-{tab}"))
        .child(paper::side_button(
            k,
            "Visible panels",
            "table-back-layout",
            false,
            |studio| {
                studio.draft_mut("@table.side").text.clear();
            },
        ))
        .child(shell::stack_title(k, "Table settings"))
        .child(shell::kicker(k, tab))
        .child(status(s, k));
    page = match tab {
        "Cover" => {
            let mut body = page.child(ruleset_art(s, k, book, layer));
            if book.built_in {
                body = body.child(restore_defaults(s, k, &book.id));
            }
            body
        }
        "Tabs" => page.child(player_tabs_panel(s, k, book, layer)),
        "Dice" => page.child(dice_looks_panel(s, k, book, layer)),
        "Mechanics" => page.child(mechanics_panel(s, k, book)),
        "Waiting" => page.child(profile_fields(s, k, book, true)),
        "Characters" => page.child(characters_panel(k, book)),
        _ => page,
    };
    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::color("#121A24"))
        .child(shell::scrolling(page).grow(1.0).min_w(0.0).min_h(0.0));
    col()
        .key("screen-settings")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(settings_tab_rail(k, tab))
        .child(page.grow(1.0).min_w(0.0))
}

fn settings_tab(s: &Studio) -> &'static str {
    s.drafts
        .get(SETTINGS_TAB)
        .map(|edit| edit.text.as_str())
        .and_then(|current| SETTINGS_TABS.iter().copied().find(|name| *name == current))
        .unwrap_or(SETTINGS_TABS[0])
}

fn characters_panel(k: &Kit, book: &crate::model::Book) -> El {
    let shipped = book
        .character_library
        .get("shipped")
        .and_then(|v| v.as_array())
        .map_or(0, Vec::len);
    let own = book.characters.len();
    col()
        .w_full()
        .gap(8.0)
        .child(shell::prose(
            k,
            "The premade characters every run of this ruleset offers, drawn on its own character sheet. The library is open in the workspace.",
        ))
        .child(shell::prose(
            k,
            &format!("{own} written for this ruleset · {shipped} included from the catalog"),
        ))
}

fn settings_tab_rail(k: &Kit, current: &str) -> El {
    let mut rail = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .py(10.0)
        .px(16.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::cream().alpha(0.10))
        .role("tablist")
        .label("Table settings");
    for &tab in SETTINGS_TABS {
        let on = tab == current;
        rail = rail.child(
            Button::new(tab)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| {
                    s.audio_menu.clear();
                    s.draft_mut(SETTINGS_TAB).text = tab.into();
                })
                .build(k)
                .key(format!("settings-tab-{tab}"))
                .role("tab")
                .label(tab)
                .checked(on)
                .help(settings_tab_help(tab)),
        );
    }
    rail
}

fn settings_tab_help(tab: &str) -> &'static str {
    match tab {
        "Cover" => "Presentation only. Name, credits and cover art do not change the plan.",
        "Tabs" => "Presentation only. The player's tab rail does not change the plan.",
        "Dice" => "Die faces, colours and engravings",
        "Mechanics" => "Hands, reactions, sanity and conditions",
        "Waiting" => "Presentation only. Lines shown while the table waits do not change the plan.",
        "Characters" => "Premade characters",
        _ => "",
    }
}

fn player_tabs_panel(s: &Studio, k: &Kit, book: &crate::model::Book, layer: &mut Vec<El>) -> El {
    let icon_choices = library_icon_choices(s);
    let mut rail = col().w_full().gap(8.0).child(shell::prose(
        k,
        "Add or remove RHSP tabs. Icons come from Assets → Icons.",
    ));
    for tab in &book.screens.rail {
        let Some(draft) = s.rules_rail_drafts.get(&tab.id) else {
            continue;
        };
        let edit = tab.id.clone();
        let change = tab.id.clone();
        let remove_id = tab.id.clone();
        let icon_id = tab.id.clone();
        let icon_pick = icon_choices.clone();
        let label = format!("{} tab name", cap_first(&tab.id));
        let menu = format!("pick-rail-icon-{}", tab.id);
        let open = s.audio_menu == menu;
        let shown = if tab.icon.is_empty() {
            "Built-in mark".to_string()
        } else {
            icon_choices
                .iter()
                .find(|(_, stored)| stored == &tab.icon)
                .map(|(name, _)| name.clone())
                .unwrap_or_else(|| tab.icon.clone())
        };
        let options: Vec<String> = std::iter::once("Built-in mark".to_string())
            .chain(icon_choices.iter().map(|(name, _)| name.clone()))
            .collect();
        rail = rail.child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    Field::new()
                        .label(&label)
                        .control(
                            TextInput::new(draft)
                                .label(&label)
                                .width(Some(220.0))
                                .on_edit(move |s: &mut Studio| s.edit_rules_rail(&edit))
                                .on_change(move |s: &mut Studio, _| s.write_rules_rail(&change))
                                .build(k)
                                .key(format!("rail-label-{}", tab.id)),
                        )
                        .build(k),
                )
                .child(
                    Select::new(&menu, &options)
                        .appearance(SelectAppearance::Field)
                        .fill()
                        .label("Icon")
                        .placeholder("Built-in mark")
                        .current(Some(shown.as_str()))
                        .open(open)
                        .on_toggle({
                            let menu = menu.clone();
                            move |s: &mut Studio| {
                                if s.audio_menu == menu {
                                    s.audio_menu.clear();
                                } else {
                                    s.audio_menu = menu.clone();
                                }
                            }
                        })
                        .on_close(|s: &mut Studio| {
                            if s.audio_menu.starts_with("pick-rail-icon-") {
                                s.audio_menu.clear();
                            }
                        })
                        .on_choose(move |s: &mut Studio, value: &str, _| {
                            s.audio_menu.clear();
                            let icon = if value == "Built-in mark" {
                                String::new()
                            } else {
                                icon_pick
                                    .iter()
                                    .find(|(label, _)| label == value)
                                    .map(|(_, stored)| stored.clone())
                                    .unwrap_or_default()
                            };
                            s.set_rules_rail_icon(&icon_id, icon);
                        })
                        .build(k, layer),
                )
                .child(
                    Button::new("Remove tab")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_rules_rail_tab(&remove_id))
                        .build(k)
                        .key(format!("rail-remove-{}", tab.id)),
                ),
        );
    }
    rail.child(
        Button::new("Add tab")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_rules_rail_tab())
            .build(k)
            .key("rail-add-tab"),
    )
}

/// The engraving a die kind is cut with: a bound choice, not a typed word.
fn pattern_select(
    s: &Studio,
    k: &Kit,
    kind: &str,
    spec: &serde_json::Value,
    layer: &mut Vec<El>,
) -> El {
    let menu = format!("pick-die-pattern-{kind}");
    let open = s.audio_menu == menu;
    let current = spec
        .get("pattern")
        .and_then(|value| value.as_str())
        .map(crate::dice::Pattern::parse)
        .unwrap_or_default();
    let options: Vec<String> = crate::dice::Pattern::ALL
        .iter()
        .map(|p| p.label().to_string())
        .collect();
    let kind_owned = kind.to_string();
    Field::new()
        .label("Pattern")
        .control(
            Select::new(&menu, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Pattern")
                .current(Some(current.label()))
                .open(open)
                .on_toggle({
                    let menu = menu.clone();
                    move |s: &mut Studio| {
                        if s.audio_menu == menu {
                            s.audio_menu.clear();
                        } else {
                            s.audio_menu = menu.clone();
                        }
                    }
                })
                .on_close(|s: &mut Studio| {
                    if s.audio_menu.starts_with("pick-die-pattern-") {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    s.set_die_kind_pattern(&kind_owned, crate::dice::Pattern::parse(value));
                })
                .build(k, layer),
        )
        .build(k)
        .key(format!("die-kind-{kind}-pattern"))
}

/// Colours the die looks offer, so a face is picked rather than a hex typed.
const DIE_COLOURS: &[(&str, &str)] = &[
    ("#c4922e", "Gold"),
    ("#121218", "Obsidian"),
    ("#0c0c10", "Black"),
    ("#c23a2e", "Blood"),
    ("#f4ecdd", "Bone"),
    ("#e8dcc8", "Parchment"),
    ("#1b2838", "Navy"),
    ("#6d4c14", "Bronze"),
    ("#1a1206", "Soot"),
    ("#a0121c", "Crimson"),
    ("#f0c8c4", "Rose"),
    ("#e0a33a", "Amber"),
    ("#f6e2a8", "Candle"),
    ("#5a1210", "Dried blood"),
    ("#2a0c0a", "Oxblood"),
    ("#1a1410", "Umber"),
];

fn dice_looks_panel(s: &Studio, k: &Kit, book: &crate::model::Book, layer: &mut Vec<El>) -> El {
    let kinds = book
        .mechanics
        .get("die_kinds")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let mut panel = col()
        .w_full()
        .gap(12.0)
        .child(shell::prose(
            k,
            "Die types, faces, colours, and patterns. The desk and phone paint from these. Boss attacks always roll 2× d20 keep-highest — chrome here, not the pair count.",
        ));
    if !kinds.is_object() || kinds.as_object().is_some_and(|map| map.is_empty()) {
        let can_seed = book.older_family() == "dicebound"
            || book
                .ruling_sections
                .iter()
                .any(|section| section.id == "die_looks");
        let mut empty = panel.child(shell::prose(
            k,
            if can_seed {
                "No die looks on this book yet. Add the Dicebound chrome set, then Save."
            } else {
                "This ruleset does not paint named die kinds. Only Dicebound-style sheets use this tab; numeric dice rules live under Engine."
            },
        ));
        if can_seed {
            empty = empty.child(
                Button::new("Add die looks")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.seed_die_kinds())
                    .build(k)
                    .key("seed-die-kinds"),
            );
        }
        return empty.child(
            Button::new("Open Engine values")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.show_engine())
                .build(k)
                .key("dice-open-engine"),
        );
    }
    for key in ["player", "enemy", "boss", "omen", "pool"] {
        let Some(spec) = kinds.get(key).filter(|value| value.is_object()) else {
            continue;
        };
        let chrome = match key {
            "enemy" => crate::desk::DieChrome::Enemy,
            "boss" => crate::desk::DieChrome::Boss,
            "omen" => crate::desk::DieChrome::Omen,
            _ => crate::desk::DieChrome::Player,
        };
        let label = spec
            .get("label")
            .and_then(|value| value.as_str())
            .unwrap_or(key);
        let preview = if key == "pool" {
            let sides = spec
                .get("sides")
                .and_then(|value| value.as_u64())
                .unwrap_or(4) as usize;
            let fill = shell::color(
                spec.get("fill")
                    .and_then(|value| value.as_str())
                    .unwrap_or("#E8DCC8"),
            );
            let rim = shell::color(
                spec.get("rim")
                    .and_then(|value| value.as_str())
                    .unwrap_or("#1B2838"),
            );
            rune::el()
                .size(64.0, 64.0)
                .shape(crate::desk::die_face_shape_for_rules(
                    sides,
                    fill,
                    rim,
                    crate::desk::die_kind_pattern(&kinds, key),
                ))
                .center()
        } else {
            crate::desk::d20_plate(k, 12, chrome, &kinds, None, 0)
        };
        let mut card = col()
            .w_full()
            .gap(8.0)
            .padding(12.0)
            .radius(4.0)
            .border(1.0, shell::edge(k))
            .key(format!("die-kind-{key}"))
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(12.0)
                    .child(preview)
                    .child(
                        col()
                            .gap(2.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .child(shell::stack_title(k, label))
                            .child(shell::kicker(k, &key.to_uppercase())),
                    ),
            );
        for field in [
            ("label", "Label"),
            ("sides", "Faces"),
            ("count", "Count"),
            ("keep", "Keep"),
            ("fill", "Fill"),
            ("rim", "Rim"),
            ("ink", "Ink"),
            ("rim_width", "Rim width"),
            ("pattern", "Pattern"),
        ] {
            if field.0 == "pattern" {
                card = card.child(pattern_select(s, k, key, spec, layer));
                continue;
            }
            let draft_key = format!("die_kinds.{key}.{}", field.0);
            let Some(draft) = s.rules_value_drafts.get(&(false, draft_key.clone())) else {
                continue;
            };
            let current = draft.text.trim().to_string();
            let kind = key.to_string();
            let field_id = field.0.to_string();
            let apply = move |s: &mut Studio, value: &str| {
                s.rules_value_drafts.insert(
                    (false, format!("die_kinds.{kind}.{field_id}")),
                    rune::TextEdit::new(value),
                );
                s.write_die_kind_field(&kind, &field_id);
            };
            card = match field.0 {
                "sides" | "count" | "rim_width" => {
                    let range = match field.0 {
                        "sides" => 2..=100,
                        "count" => 1..=4,
                        _ => 1..=8,
                    };
                    card.child(pickers::number_opt(
                        k,
                        s,
                        &format!("die:{key}.{}", field.0),
                        field.1,
                        current.parse::<i64>().ok(),
                        range,
                        false,
                        move |s, picked| {
                            if let Some(n) = picked {
                                apply(s, &n.to_string());
                            }
                        },
                    ))
                }
                "keep" => {
                    let options: Vec<(String, String)> = [
                        ("all", "All dice count"),
                        ("highest", "Keep the highest"),
                        ("lowest", "Keep the lowest"),
                    ]
                    .iter()
                    .map(|(v, l)| ((*v).to_string(), (*l).to_string()))
                    .collect();
                    card.child(pickers::select(
                        k,
                        layer,
                        s,
                        &format!("pick-die-keep-{key}"),
                        field.1,
                        &options,
                        &current.to_lowercase(),
                        move |s, value| apply(s, value),
                    ))
                }
                "fill" | "rim" | "ink" => {
                    let mut presets: Vec<(String, String)> = DIE_COLOURS
                        .iter()
                        .map(|(hex, name)| ((*hex).to_string(), format!("{name} {hex}")))
                        .collect();
                    if !current.is_empty()
                        && !presets
                            .iter()
                            .any(|(hex, _)| *hex == current.to_lowercase())
                    {
                        presets.push((current.to_lowercase(), format!("Custom {current}")));
                    }
                    let swatch = rune::el()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .fill(shell::color(&current))
                        .border(1.0, shell::cream().alpha(0.3));
                    let edit_kind = key.to_string();
                    let edit_field = field.0.to_string();
                    let write_kind = key.to_string();
                    let write_field = field.0.to_string();
                    card.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_end()
                            .child(col().grow(1.0).min_w(0.0).child(pickers::select(
                                k,
                                layer,
                                s,
                                &format!("pick-die-{}-{key}", field.0),
                                field.1,
                                &presets,
                                &current.to_lowercase(),
                                move |s, value| apply(s, value),
                            )))
                            .child(swatch)
                            .child(
                                col().w(110.0).child(
                                    Field::new()
                                        .label("Hex")
                                        .control(
                                            TextInput::new(draft)
                                                .label("Hex")
                                                .width(None)
                                                .on_edit(move |s: &mut Studio| {
                                                    s.edit_rules_value(
                                                        false,
                                                        &format!(
                                                            "die_kinds.{edit_kind}.{edit_field}"
                                                        ),
                                                    )
                                                })
                                                .on_change(move |s: &mut Studio, _| {
                                                    s.write_die_kind_field(
                                                        &write_kind,
                                                        &write_field,
                                                    );
                                                })
                                                .build(k)
                                                .key(format!("die-kind-{key}-{}", field.0)),
                                        )
                                        .build(k),
                                ),
                            ),
                    )
                }
                _ => {
                    let edit_kind = key.to_string();
                    let edit_field = field.0.to_string();
                    let write_kind = key.to_string();
                    let write_field = field.0.to_string();
                    card.child(
                        Field::new()
                            .label(field.1)
                            .control(
                                TextInput::new(draft)
                                    .label(field.1)
                                    .width(None)
                                    .on_edit(move |s: &mut Studio| {
                                        s.edit_rules_value(
                                            false,
                                            &format!("die_kinds.{edit_kind}.{edit_field}"),
                                        )
                                    })
                                    .on_change(move |s: &mut Studio, _| {
                                        s.write_die_kind_field(&write_kind, &write_field);
                                    })
                                    .build(k)
                                    .key(format!("die-kind-{key}-{}", field.0)),
                            )
                            .build(k),
                    )
                }
            };
        }
        panel = panel.child(card);
    }
    panel
}

fn mechanics_panel(_s: &Studio, k: &Kit, book: &crate::model::Book) -> El {
    let mut flags = col()
        .w_full()
        .gap(6.0)
        .child(shell::prose(
            k,
            "Table capabilities only. Dice counts, DCs, attributes, and other numbers live under Engine.",
        ))
        .child(
            Button::new("Open Engine values")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.show_engine())
                .build(k)
                .w_full()
                .key("mechanics-open-engine"),
        );
    for (key, label) in [
        ("hands", "Hands"),
        ("reactions", "Reactions"),
        ("improvised", "Improvised"),
        ("sanity", "Sanity"),
        ("conditions", "Conditions"),
    ] {
        if let Some(on) = book.flags.get(key) {
            let detail = if key == "hands" {
                book.mechanics
                    .get("hand_slots")
                    .and_then(|value| value.as_i64())
                    .map(|slots| format!(" · {slots} slots"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            flags = flags.child(pickers::switch(
                k,
                &format!("{label}{detail}"),
                &format!("rules-flag-{key}"),
                *on,
                move |s: &mut Studio| s.toggle_rules_flag(key),
            ));
        }
    }
    flags
}

fn restore_defaults(s: &Studio, k: &Kit, book_id: &str) -> El {
    let confirm = s.pending_delete.as_deref() == Some(&format!("reset-rules:{book_id}"));
    let mut actions = row().gap(8.0).child(
        Button::new(if confirm {
            "Confirm restore"
        } else {
            "Restore defaults"
        })
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut Studio| s.reset_rules_profile())
        .build(k)
        .key("restore-rules"),
    );
    if confirm {
        actions = actions.child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.pending_delete = None)
                .build(k),
        );
    }
    actions
}

fn ruleset_art(s: &Studio, k: &Kit, book: &crate::model::Book, layer: &mut Vec<El>) -> El {
    let choices = library_art_choices(s, &book.art);
    let shown = choices
        .iter()
        .find(|(_, stored)| stored == &book.art)
        .map(|(label, _)| label.clone())
        .unwrap_or_else(|| {
            if book.art.is_empty() {
                "Default cover".to_string()
            } else {
                book.art.clone()
            }
        });
    let options: Vec<String> = choices.iter().map(|(label, _)| label.clone()).collect();
    let pick = choices.clone();
    let open = s.audio_menu == "pick-ruleset-art";
    let pixels = crate::pictures::open_book_cover(&book.art, &book.id);
    let mut plate = rune::el()
        .key("ruleset-art-plate")
        .w(160.0)
        .h(234.0)
        .radius(2.0)
        .fill(shell::color("#121A24"))
        .border(1.0, shell::color("#243447"))
        .clip_soft(0.0);
    if let Some(pixels) = pixels.as_ref() {
        plate = plate.child(
            rune::el()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(pixels, rune::SurfaceFit::Fill),
        );
    } else {
        plate = plate.child(
            col()
                .w_full()
                .h_full()
                .items_center()
                .justify_center()
                .child(
                    text("Default cover")
                        .font(k.ty.small)
                        .color(shell::cream().alpha(0.6)),
                ),
        );
    }
    let editable = s.book_editable();
    let name_edit = s.drafts.get("book-name");
    let mut cover = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Cover"))
        .child(shell::prose(
            k,
            if editable {
                "Name the book, set credits, and pick art from Assets, or Default cover to clear a custom plate."
            } else {
                "Catalog ruleset. Credits and cover are read-only — make a copy to edit."
            },
        ));
    if !editable {
        let copy_id = book.id.clone();
        cover = cover.child(shell::ownership_lock_banner(
            k,
            "ruleset",
            &book.id,
            move |s: &mut Studio| s.duplicate_ruleset(&copy_id),
        ));
    }
    if editable {
        if let Some(edit) = name_edit {
            cover = cover.child(
                Field::new()
                    .label("Name")
                    .control(
                        TextInput::new(edit)
                            .label("Name")
                            .width(None)
                            .on_edit(|s: &mut Studio| {
                                s.drafts
                                    .entry("book-name".into())
                                    .or_insert_with(|| rune::TextEdit::new(""))
                            })
                            .on_change(|s: &mut Studio, _| {
                                if let Some(name) =
                                    s.drafts.get("book-name").map(|e| e.text.clone())
                                {
                                    s.set_book_name(name);
                                }
                            })
                            .build(k)
                            .key("book-name"),
                    )
                    .build(k),
            );
        }
        cover = cover.child(shell::credit_editor(k, s, "book", |s, role, value| {
            s.set_book_credit_field(role, value);
        }));
        cover = cover
            .child(
                Select::new("pick-ruleset-art", &options)
                    .appearance(SelectAppearance::Field)
                    .fill()
                    .label("Cover")
                    .placeholder("Default cover")
                    .current(Some(shown.as_str()))
                    .open(open)
                    .on_toggle(|s: &mut Studio| {
                        if s.audio_menu == "pick-ruleset-art" {
                            s.audio_menu.clear();
                        } else {
                            s.audio_menu = "pick-ruleset-art".into();
                        }
                    })
                    .on_close(|s: &mut Studio| {
                        if s.audio_menu == "pick-ruleset-art" {
                            s.audio_menu.clear();
                        }
                    })
                    .on_choose(move |s: &mut Studio, value: &str, _| {
                        let next = pick
                            .iter()
                            .find(|(label, _)| label == value)
                            .map(|(_, stored)| stored.clone())
                            .unwrap_or_default();
                        s.audio_menu.clear();
                        if next.is_empty() {
                            s.set_book_art("");
                            return;
                        }
                        if let Some((owner, name)) = next.split_once('|') {
                            if let Some(stored) = s.adopt_ruleset_art(owner, name) {
                                s.set_book_art(&stored);
                            }
                        } else {
                            s.set_book_art(&next);
                        }
                    })
                    .build(k, layer),
            )
            .child(plate);
    } else {
        cover = cover
            .child(shell::prose(k, &book.name).key("book-name-locked"))
            .child(shell::shop_credit_pills(k, &book.credit))
            .child(plate);
    }
    cover
}

fn library_art_choices(s: &Studio, current: &str) -> Vec<(String, String)> {
    let mut choices = vec![("Default cover".to_string(), String::new())];
    let mut labels = vec!["Default cover".to_string()];
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.art && !file.portrait {
            continue;
        }
        let stored = format!("{}|{}", file.file, file.name);
        let mut label = format!("{} · {}", file.name, file.scenario);
        if labels.iter().any(|row| row == &label) {
            label = format!("{label} · {}", file.file);
        }
        labels.push(label.clone());
        choices.push((label, stored));
    }
    if !current.is_empty() && choices.iter().all(|(_, stored)| stored != current) {
        choices.push((current.to_string(), current.to_string()));
    }
    choices
}

fn library_icon_choices(s: &Studio) -> Vec<(String, String)> {
    let mut choices = Vec::new();
    let mut labels = Vec::new();
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.icon {
            continue;
        }
        let stored = format!("{}|{}", file.file, file.name);
        let mut label = format!("{} · {}", file.name, file.scenario);
        if labels.iter().any(|row| row == &label) {
            label = format!("{label} · {}", file.file);
        }
        labels.push(label.clone());
        choices.push((label, stored));
    }
    choices
}

pub(super) fn profile_fields(s: &Studio, k: &Kit, book: &crate::model::Book, wait: bool) -> El {
    if wait {
        return waiting_lines_panel(s, k, book);
    }
    engine_values_panel(s, k, book)
}

fn cap_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// What the table is doing while a waiting line shows.
fn wait_name(key: &str) -> String {
    match key {
        "cure" => "Curing".into(),
        "equip" => "Readying a card".into(),
        "examine" => "Examining".into(),
        "idle" => "Nothing is happening".into(),
        "improvise" => "Improvising".into(),
        "listen" => "Listening".into(),
        "look" => "Looking around".into(),
        "move" => "Moving".into(),
        "react" => "Answering a blow".into(),
        "resolve" => "Taking the blow".into(),
        "scene" => "Holding the scene".into(),
        "steal" => "Stealing".into(),
        "stow" => "Stowing".into(),
        "strike" => "Striking".into(),
        "take" => "Taking".into(),
        "talk" => "Talking".into(),
        "wait" => "Waiting".into(),
        other => cap_first(&other.replace('_', " ")),
    }
}

fn waiting_lines_panel(s: &Studio, k: &Kit, book: &crate::model::Book) -> El {
    let mut group = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Waiting lines"))
        .child(shell::prose(
            k,
            "Copy shown while the table waits on a path.",
        ));
    if book.wait_lines.is_empty() {
        return group.child(shell::prose(k, "No waiting lines on this ruleset."));
    }
    for key in book.wait_lines.keys() {
        group = group.child(profile_value_field(s, k, true, key, &wait_name(key)));
    }
    group
}

fn ruling_section_head(
    s: &Studio,
    k: &Kit,
    book: &crate::model::Book,
    section: &crate::model::RulingSection,
) -> El {
    if !s.book_editable() {
        return shell::stack_title(k, &section.title);
    }
    let book_id = book.id.as_str();
    let title_key = format!("ruling-title-{book_id}-{}", section.id);
    let line_key = format!("ruling-line-{book_id}-{}", section.id);
    let title = s
        .drafts
        .get(&title_key)
        .cloned()
        .unwrap_or_else(|| rune::TextEdit::new(&section.title));
    let line = s
        .drafts
        .get(&line_key)
        .cloned()
        .unwrap_or_else(|| rune::TextEdit::new(&section.sentence));
    let id_seed = section.id.clone();
    let id_commit = section.id.clone();
    let id_line_seed = section.id.clone();
    let id_line_commit = section.id.clone();
    let id_up = section.id.clone();
    let id_down = section.id.clone();
    let id_remove = section.id.clone();
    let title_edit = title_key.clone();
    let title_read = title_key.clone();
    let line_edit = line_key.clone();
    let line_read = line_key.clone();
    col()
        .w_full()
        .gap(8.0)
        .child(
            Field::new()
                .label("Group")
                .control(
                    TextInput::new(&title)
                        .label("Group")
                        .width(None)
                        .on_edit(move |s: &mut Studio| {
                            let current = s
                                .open_book_doc()
                                .and_then(|book| {
                                    book.ruling_sections
                                        .iter()
                                        .find(|section| section.id == id_seed)
                                })
                                .map(|section| section.title.clone())
                                .unwrap_or_default();
                            s.drafts
                                .entry(title_edit.clone())
                                .or_insert_with(|| rune::TextEdit::new(&current))
                        })
                        .on_change(move |s: &mut Studio, _| {
                            let text = s
                                .drafts
                                .get(&title_read)
                                .map(|edit| edit.text.clone())
                                .unwrap_or_default();
                            s.rename_ruling_section(&id_commit, text);
                        })
                        .build(k)
                        .key(format!("ruling-title-{}", section.id)),
                )
                .build(k),
        )
        .child(
            Field::new()
                .label("Line")
                .control(
                    TextArea::new(&line)
                        .label("Line")
                        .width(None)
                        .rows(3)
                        .on_edit(move |s: &mut Studio| {
                            let current = s
                                .open_book_doc()
                                .and_then(|book| {
                                    book.ruling_sections
                                        .iter()
                                        .find(|section| section.id == id_line_seed)
                                })
                                .map(|section| section.sentence.clone())
                                .unwrap_or_default();
                            s.drafts
                                .entry(line_edit.clone())
                                .or_insert_with(|| rune::TextEdit::new(&current))
                        })
                        .on_change(move |s: &mut Studio, _| {
                            let text = s
                                .drafts
                                .get(&line_read)
                                .map(|edit| edit.text.clone())
                                .unwrap_or_default();
                            s.set_ruling_sentence(&id_line_commit, text);
                        })
                        .build(k)
                        .key(format!("ruling-line-{}", section.id)),
                )
                .build(k),
        )
        .child(shell::prose(
            k,
            "Words in {braces} fill from the values below. The filled line is what a reader sees.",
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Up")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.move_ruling_section(&id_up, -1))
                        .build(k)
                        .key(format!("ruling-up-{}", section.id)),
                )
                .child(
                    Button::new("Down")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.move_ruling_section(&id_down, 1))
                        .build(k)
                        .key(format!("ruling-down-{}", section.id)),
                )
                .child(
                    Button::new("Remove group")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_ruling_section(&id_remove))
                        .build(k)
                        .key(format!("ruling-remove-{}", section.id)),
                ),
        )
}

fn ruling_field_group(
    s: &Studio,
    k: &Kit,
    book: &crate::model::Book,
    key: &str,
    here: &str,
    control: El,
    layer: &mut Vec<El>,
) -> El {
    if !s.book_editable() || book.ruling_sections.len() < 2 {
        return control;
    }
    let options: Vec<String> = book
        .ruling_sections
        .iter()
        .map(|section| section_option(book, section))
        .collect();
    let current = book
        .ruling_sections
        .iter()
        .find(|section| section.id == here)
        .map(|section| section_option(book, section))
        .unwrap_or_else(|| "Other".into());
    let menu = format!("ruling-group-{key}");
    let open = s.audio_menu == menu;
    let field_key = key.to_string();
    let sections: Vec<(String, String)> = book
        .ruling_sections
        .iter()
        .map(|section| (section_option(book, section), section.id.clone()))
        .collect();
    control.child(crate::pickers::keyed(
        format!("ruling-group-{key}"),
        Select::new(&menu, &options)
            .appearance(SelectAppearance::Inline)
            .label("Group")
            .placeholder("Other")
            .current(Some(current.as_str()))
            .open(open)
            .on_toggle({
                let menu = menu.clone();
                move |s: &mut Studio| {
                    if s.audio_menu == menu {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = menu.clone();
                    }
                }
            })
            .on_choose(move |s: &mut Studio, chosen: &str, _| {
                s.audio_menu.clear();
                if let Some((_, id)) = sections.iter().find(|(label, _)| label == chosen) {
                    s.move_ruling_field(&field_key, id);
                }
            })
            .build(k, layer),
    ))
}

fn section_option(book: &crate::model::Book, section: &crate::model::RulingSection) -> String {
    let shared = book
        .ruling_sections
        .iter()
        .filter(|other| other.title == section.title)
        .count()
        > 1;
    if shared {
        format!("{} ({})", section.title, section.id)
    } else {
        section.title.clone()
    }
}

fn family_engine_key(key: &str) -> bool {
    matches!(
        key,
        "reactions_per_round"
            | "failed_counter_resolves"
            | "die_count"
            | "die_sides"
            | "face_cap"
            | "point_budget"
            | "prof_divisor"
            | "prof_cap"
            | "crit_face"
            | "fumble_face"
            | "crit_multiplier"
            | "verb_phase"
            | "again"
            | "botch"
            | "marginal_at"
            | "complete_at"
            | "exceptional_at"
    )
}

fn value_control(s: &Studio, k: &Kit, book: &crate::model::Book, key: &str, control: El) -> El {
    if s.compiles_from_rules() && family_engine_key(key) {
        return col()
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .key(format!("value-family-{key}"))
            .child(shell::kicker(k, "Built-in family engine"))
            .child(shell::prose(k, "A new ruleset does not run this setting."));
    }
    let _ = book;
    control
}

fn add_value_buttons(k: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(value_button(
            k,
            "Add a number",
            "value-add-number",
            "number",
        ))
        .child(value_button(
            k,
            "Add a switch",
            "value-add-switch",
            "switch",
        ))
        .child(value_button(k, "Add a list", "value-add-list", "list"))
        .child(value_button(k, "Add a die", "value-add-dice", "dice"))
        .child(value_button(k, "Add a table", "value-add-table", "table"))
}

fn value_button(k: &Kit, label: &str, key: &str, kind: &'static str) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| s.add_engine_value(kind))
        .build(k)
        .key(key)
}

fn with_readers(s: &Studio, k: &Kit, key: &str, control: El) -> El {
    let mut block = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .key(format!("value-{key}"))
        .child(control);
    if key == "reactions_per_round" {
        block = block.child(reaction_limit_value(s, k));
    }
    if let Some(readers) = crate::procedure_ui::read_by(s, k, key) {
        block = block.child(readers);
    }
    block
}

/// Type, default, the live allowance, and what one extra response does.
fn reaction_limit_value(s: &Studio, k: &Kit) -> El {
    let current = s
        .mechanic("reactions_per_round")
        .and_then(|value| value.as_i64())
        .unwrap_or(1)
        .clamp(1, 9);
    let case = if current == 1 {
        "One response. A second is refused.".to_string()
    } else {
        format!("{current} responses. The next is refused.")
    };
    let standing = if current == 1 {
        "Using the default."
    } else {
        "Override."
    };
    let standing_key = if current == 1 {
        "value-reactions-inherited"
    } else {
        "value-reactions-override"
    };
    col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .key("value-reactions-facts")
        .child(shell::prose(k, "Type. Number").key("value-reactions-type-number"))
        .child(shell::prose(k, "Default. 1").key("value-reactions-default-1"))
        .child(
            shell::prose(k, &format!("Current. {current}"))
                .key(format!("value-reactions-current-{current}")),
        )
        .child(
            shell::prose(
                k,
                &format!("Open the pool sets the reaction allowance to {current}."),
            )
            .key(format!("value-reactions-step-{current}")),
        )
        .child(shell::prose(k, &case).key(format!("value-reactions-case-{current}")))
        .child(shell::prose(k, standing).key(standing_key))
}

fn engine_values_panel(s: &Studio, k: &Kit, book: &crate::model::Book) -> El {
    let mut group = col()
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .child(shell::kicker(k, "Engine values"))
        .child(shell::prose(
            k,
            "Numbers and switches this ruleset’s resolution model runs. A procedure that names one is listed under it. The groups are a reading of this sheet: name them, rewrite the line, and move a value. The table still runs the values, not the group titles.",
        ));
    if s.compiles_from_rules() && s.book_editable() {
        group = group
            .child(pickers::text_line(
                k,
                s,
                "@engine.value.name",
                "Name",
                |_, _| {},
            ))
            .child(pickers::text_line(
                k,
                s,
                "@engine.value.amount",
                "Amount",
                |_, _| {},
            ))
            .child(add_value_buttons(k));
    }
    if book.mechanics.is_empty() {
        return group.child(shell::prose(k, "No engine values on this ruleset."));
    }

    let mut claimed = std::collections::BTreeSet::new();
    let mut layer = Vec::new();
    let sections = book.ruling_sections.clone();

    // Sheet copy is intro-only (no fields) — keep it as a quiet note, not an empty card.
    if let Some(sheet) = sections.iter().find(|section| section.id == "sheet") {
        let blurb = fill_ruling_sentence(s, &sheet.sentence, &sheet.fields);
        if !blurb.is_empty() {
            group = group.child(shell::prose(k, &blurb).key("ruling-sheet-note"));
        }
    }

    for section in &sections {
        if section.id == "sheet" {
            continue;
        }
        let present: Vec<_> = section
            .fields
            .iter()
            .filter(|field| field.key != "procedures" && book.mechanics.contains_key(&field.key))
            .collect();
        if present.is_empty() && !s.book_editable() {
            continue;
        }
        for field in &present {
            claimed.insert(field.key.clone());
        }
        let mut panel = col()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .padding(12.0)
            .radius(4.0)
            .border(1.0, shell::edge(k))
            .key(format!("ruling-{}", section.id));
        panel = panel.child(ruling_section_head(s, k, book, section));
        if !section.runs {
            panel = panel.child(shell::kicker(k, "Stored · not applied by the engine yet"));
        }
        let blurb = fill_ruling_sentence(s, &section.sentence, &section.fields);
        if !blurb.is_empty() {
            panel = panel.child(shell::prose(k, &blurb));
        }
        let mut numbers = row().w_full().gap(12.0).flex_wrap();
        let mut pending = 0;
        for field in present {
            let control = value_control(
                s,
                k,
                book,
                &field.key,
                crate::engine_values::field(s, k, book, field),
            );
            let control = with_readers(s, k, &field.key, control);
            let control =
                ruling_field_group(s, k, book, &field.key, &section.id, control, &mut layer);
            if field.kind == "int" {
                numbers = numbers.child(control);
                pending += 1;
                continue;
            }
            if pending > 0 {
                panel = panel.child(numbers);
                numbers = row().w_full().gap(12.0).flex_wrap();
                pending = 0;
            }
            panel = panel.child(control);
        }
        if pending > 0 {
            panel = panel.child(numbers);
        }
        group = group.child(panel);
    }

    if s.book_editable() {
        group = group.child(
            Button::new("Add a group")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.add_ruling_section())
                .build(k)
                .key("ruling-add-group"),
        );
    }

    let leftovers: Vec<_> = book
        .mechanics
        .keys()
        .filter(|key| *key != "procedures" && !claimed.contains(*key))
        .cloned()
        .collect();
    if !leftovers.is_empty() {
        let mut panel = col()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .padding(12.0)
            .radius(4.0)
            .border(1.0, shell::edge(k))
            .key("ruling-other")
            .child(shell::stack_title(k, "Other"))
            .child(shell::prose(
                k,
                "Extra values on this ruleset that are not part of a named group.",
            ));
        for key in leftovers {
            if let Some(value) = book.mechanics.get(&key) {
                let control = value_control(
                    s,
                    k,
                    book,
                    &key,
                    crate::engine_values::loose_field(s, k, &key, value),
                );
                let control = with_readers(s, k, &key, control);
                panel = panel.child(ruling_field_group(
                    s, k, book, &key, "", control, &mut layer,
                ));
            }
        }
        group = group.child(panel);
    }
    for overlay in layer {
        group = group.child(overlay);
    }
    group
}

fn profile_value_field(s: &Studio, k: &Kit, wait: bool, key: &str, label: &str) -> El {
    let Some(draft) = s.rules_value_drafts.get(&(wait, key.to_string())) else {
        return col();
    };
    let id = key.to_string();
    let multiline = !wait
        && (draft.text.contains('\n')
            || draft.text.trim_start().starts_with('{')
            || draft.text.trim_start().starts_with('['));
    let control = if multiline {
        TextArea::new(draft)
            .label(label)
            .width(None)
            .rows(6)
            .on_edit(move |s: &mut Studio| s.edit_rules_value(wait, &id))
            .on_change(|s: &mut Studio, _| s.dirty = true)
            .build(k)
            .key(format!("profile-{wait}-{key}"))
    } else {
        TextInput::new(draft)
            .label(label)
            .width(None)
            .on_edit(move |s: &mut Studio| s.edit_rules_value(wait, &id))
            .on_change(|s: &mut Studio, _| s.dirty = true)
            .build(k)
            .key(format!("profile-{wait}-{key}"))
    };
    Field::new().label(label).control(control).build(k)
}

fn fill_ruling_sentence(
    s: &Studio,
    template: &str,
    fields: &[crate::model::RulingField],
) -> String {
    if template.trim().is_empty() {
        return String::new();
    }
    let mut out = template.to_string();
    for field in fields {
        let needle = format!("{{{}}}", field.key);
        if !out.contains(&needle) {
            continue;
        }
        let raw = s
            .rules_value_drafts
            .get(&(false, field.key.clone()))
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        out = out.replace(&needle, &format_ruling_value(raw, &field.kind));
    }
    out
}

fn format_ruling_value(raw: &str, kind: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "…".into();
    }
    match kind {
        "bool" => match trimmed {
            "true" => "on".into(),
            "false" => "off".into(),
            other => other.to_string(),
        },
        "lines" => match serde_json::from_str::<Vec<String>>(trimmed) {
            Ok(rows) if !rows.is_empty() => rows.join(", "),
            _ => trimmed.to_string(),
        },
        "map" => {
            match serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(trimmed) {
                Ok(map) if !map.is_empty() => map
                    .into_iter()
                    .map(|(key, value)| match value {
                        serde_json::Value::Number(n) => format!("{key} {n}"),
                        serde_json::Value::String(text) => format!("{key} {text}"),
                        other => format!("{key} {other}"),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => trimmed.to_string(),
            }
        }
        _ => trimmed.to_string(),
    }
}

fn status(s: &Studio, k: &Kit) -> El {
    let status = s.page_status();
    if status.is_empty() {
        return col().key("status-line");
    }
    text(status.to_string())
        .key("status-line")
        .font(k.ty.small)
        .color(shell::status_color(status))
        .wrap()
        .w_full()
        .min_w(0.0)
}
