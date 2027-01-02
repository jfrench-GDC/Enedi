//! The character sheet: a full page for one person, and beside it what the AI GM
//! would be given about them.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use enedi_core::character_brief::{Brief, Part, brief};
use rune::{El, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SidebarRow, SidebarSection, TextArea, TextInput};

use super::{pair, portrait_choice, select, select_bare};
use crate::model::{Person, Scenario, SheetRow, Studio, cell_key, place_key, word_key};
use crate::{icons, paper, shell};

/// The parts of the sheet: the key of each, and its title.
const PARTS: [(&str, &str); 8] = [
    ("is", "Who {they} {are}"),
    ("looks", "How {they} look{s}"),
    ("drives", "What drives {them}"),
    ("talks", "How {they} talk{s}"),
    ("people", "Who {they} know{s}"),
    ("places", "Where {they} know{s}"),
    ("knows", "What {they} know{s}"),
    ("keeps", "What {they} keep{s} to {themself}"),
];

/// How to speak of the person, from the pronouns the author wrote. Any that are
/// not one of these sets, and none at all, read as "they".
struct Say([&'static str; 6]);

impl Say {
    fn of(person: &Person) -> Self {
        let written = person.sheet.words.get("pronouns");
        let written = written.map(|words| words.trim().to_lowercase());
        Self(match written.as_deref() {
            Some("she/her" | "she/her/hers") => ["she", "her", "her", "herself", "is", "s"],
            Some("he/him" | "he/him/his") => ["he", "him", "his", "himself", "is", "s"],
            Some("it/its") => ["it", "it", "its", "itself", "is", "s"],
            _ => ["they", "them", "their", "themself", "are", ""],
        })
    }

    fn say(&self, words: &str) -> String {
        let [they, them, their, themself, are, s] = self.0;
        let is_not = if s.is_empty() { "don’t" } else { "doesn’t" };
        let has_not = if s.is_empty() {
            "haven’t"
        } else {
            "hasn’t"
        };
        let line = words
            .replace("{They}", &capital(they))
            .replace("{they}", they)
            .replace("{them}", them)
            .replace("{their}", their)
            .replace("{themself}", themself)
            .replace("{are}", are)
            .replace("{don't}", is_not)
            .replace("{haven't}", has_not)
            .replace("{s}", s);
        capital(&line)
    }
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// The parts of the open sheet, for the outline. A press scrolls to one.
pub fn outline(s: &Studio, k: &Kit) -> Option<SidebarSection> {
    let person = s.open_character()?;
    let say = Say::of(person);
    let mut section = SidebarSection::new(person.name.clone());
    for (key, title) in PARTS {
        section = section.row(
            SidebarRow::new(say.say(title))
                .on_select(move |_: &mut Studio, tx| {
                    tx.scroll_into_view(format!("sheet-part-{key}"));
                })
                .build(k)
                .key(format!("to-sheet-{key}")),
        );
    }
    Some(section)
}

/// What the sheet needs to draw itself.
struct Page<'a> {
    s: &'a Studio,
    k: Kit,
    scene: &'a Scenario,
    person: &'a Person,
    say: Say,
    brief: Rc<Result<Brief, String>>,
    narrow: bool,
}

pub fn page(s: &Studio, layer: &mut Vec<El>) -> Option<El> {
    let person = s.open_character()?;
    let scene = s.open_scenario()?;
    let page = Page {
        s,
        k: shell::paper_kit(),
        scene,
        person,
        say: Say::of(person),
        brief: brief_of(scene, &person.id),
        narrow: s.sheet_width < 620.0,
    };
    let mut body = col().w_full().min_w(0.0).gap(28.0).child(page.head());
    for (key, title) in PARTS {
        let part = page.part(key, layer);
        body = body.child(paper::hairline()).child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(16.0)
                .child(paper::section_title(&page.k, &page.say.say(title)))
                .child(part)
                .key(format!("sheet-part-{key}")),
        );
    }
    let column = col()
        .w_full()
        .max_w(900.0)
        .min_w(0.0)
        .shrink()
        .px(if page.narrow { 16.0 } else { 34.0 })
        .pt(26.0)
        .pb(65.0)
        .child(body);
    let sheet = row().w_full().min_w(0.0).justify_center().child(column);
    Some(
        shell::scrolling(sheet)
            .fill(paper::paper())
            .on_layout_tx(|s: &mut Studio, rect: [f32; 4], tx| {
                if (s.sheet_width - rect[2]).abs() > 0.5 {
                    s.sheet_width = rect[2];
                    tx.instant();
                }
            })
            .key(format!("character-{}", person.id)),
    )
}

impl Page<'_> {
    fn head(&self) -> El {
        let portrait = &self.person.portrait;
        let token = if portrait.is_empty() || portrait.contains('|') {
            portrait.clone()
        } else {
            format!("{}|{portrait}", self.scene.file)
        };
        let mut line = row().w_full().min_w(0.0).gap(20.0).center_y();
        if let Some(pixels) = crate::pictures::open_scenario_art(&token) {
            line = line.child(
                el().size(104.0, 104.0)
                    .pixels_fit(&pixels, rune::SurfaceFit::Fill)
                    .border(1.0, paper::rule())
                    .label(format!("{}'s portrait", self.person.name)),
            );
        }
        let place = self.place_name(&self.person.place);
        let found = match place.is_empty() {
            true => "Not placed anywhere yet".to_string(),
            false => format!("Usually found at {place}"),
        };
        line.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(self.person.name.clone())
                        .font(rune::TextStyle {
                            line_height: 50.0,
                            ..shell::serif(&self.k, 43.0)
                        })
                        .color(paper::ink())
                        .wrap(),
                )
                .child(paper::support(&self.k, &found)),
        )
        .child(
            Button::new("All people")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.close_character_sheet())
                .build(&self.k)
                .key("close-character"),
        )
    }

    fn part(&self, key: &str, layer: &mut Vec<El>) -> El {
        let part = col().w_full().min_w(0.0).gap(16.0);
        match key {
            "is" => part
                .child(self.note("Every field on this sheet is optional."))
                .child(self.across(vec![
                    self.held("Name", "name", false, ""),
                    self.line("Also called", "aliases", ""),
                    self.line("Pronouns", "pronouns", ""),
                ]))
                .child(self.across(vec![
                    self.line("Age", "age", ""),
                    self.line("Origin", "origin", ""),
                    self.places(layer, "Usually found at", "place"),
                ]))
                .child(self.across(vec![
                    self.area("In short", "short_description", ""),
                    portrait_choice(&self.k, self.s, layer),
                ])),
            "looks" => part
                .child(self.note("Anyone who can see {them} knows this."))
                .child(self.across(vec![
                    self.area("Appearance", "appearance", ""),
                    self.area("Clothing", "clothing", ""),
                ]))
                .child(self.across(vec![
                    self.line("How {they} move{s}", "movement", ""),
                    self.line("What stands out", "distinguishing_features", ""),
                ])),
            "drives" => part
                .child(self.note("This shapes what {they} say{s}. It is never read out."))
                .child(self.across(vec![
                    self.held("Personality", "personality", true, ""),
                    self.held("Goals", "motivations", true, ""),
                ]))
                .child(self.across(vec![
                    self.area("What {they} believe{s}", "values", ""),
                    self.area("Fears", "fears", ""),
                ]))
                .child(self.area("Backstory", "backstory", "")),
            "talks" => part
                .child(self.note("The AI GM follows this for every line {they} speak{s}."))
                .child(self.across(vec![
                    self.area("Voice", "voice", ""),
                    self.area("Mannerisms", "mannerisms", ""),
                ]))
                .child(self.area(
                    "Lines {they} might say",
                    "dialogue_exemplars",
                    "One on each line. They set the tone, and are not to be repeated word for word.",
                )),
            "people" => self.people(part, layer),
            "places" => self.known_places(part, layer),
            "knows" => self.orders(part
                .child(self.note(
                    "What isn’t here, and what {they} {haven't} seen or heard in play, {they} can’t tell.",
                ))
                .child(self.held("Knows", "knowledge", true, "One on each line."))
                .child(self.across(vec![
                    self.area(
                        "Wrongly believes",
                        "false_beliefs",
                        "One on each line. {They} say{s} this as if it were true.",
                    ),
                    self.area(
                        "Knows nothing of",
                        "knowledge_boundaries",
                        "One on each line. {They} say{s} {they} {don't} know.",
                    ),
                ])), layer),
            _ => self.kept(part, layer),
        }
    }

    fn people(&self, part: El, layer: &mut Vec<El>) -> El {
        let rows = self.rows("knows");
        let mut part = part.child(self.note(
            "Pick people from this adventure. Each side has its own feeling, so two people can see it differently.",
        ));
        for (line, others) in self.offers() {
            let last = others.len() == 1;
            let other = others[0].clone();
            let name = self.person_name(&other);
            let me = self.person.id.clone();
            let (note, declined) = (line.clone(), other.clone());
            part = part.child(
                self.wide()
                    .gap(12.0)
                    .items_start()
                    .padding(13.0)
                    .border(1.0, shell::brass())
                    .border_dash(3.0, 3.0)
                    .child(
                        paper::support(
                            &self.k,
                            &format!(
                                "The notes say “{line}”. Link {} to {name}?",
                                self.person.name
                            ),
                        )
                        .color(paper::ink())
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(
                        Button::new("Link them")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut Studio| s.link_character(&note, &other, last))
                            .build(&self.k)
                            .key(format!("link-{declined}")),
                    )
                    .child(
                        Button::new("No")
                            .variant(ButtonVariant::Outline)
                            .on_press({
                                let declined = declined.clone();
                                move |s: &mut Studio| {
                                    s.declined_links.insert((me.clone(), declined.clone()));
                                }
                            })
                            .build(&self.k)
                            .key(format!("no-link-{declined}")),
                    ),
            );
        }
        if !rows.is_empty() {
            part = part.child(self.headings(&[
                "Person",
                "Is {their}",
                "{they} feel{s}",
                "They feel about {them}",
            ]));
        }
        for (at, held) in rows.iter().enumerate() {
            let chosen = cell(held, "person");
            let mut options = vec![pair("", "Choose…")];
            let people = self
                .scene
                .people
                .iter()
                .filter(|row| row.id != self.person.id);
            options.extend(people.map(|row| pair(&row.id, &row.name)));
            let sheets = self.scene.sheets.iter();
            options.extend(sheets.map(|row| (row.id.clone(), format!("{} (player)", row.name))));
            let key = cell_key("knows", at, "person");
            let who = self.pick(layer, "Person", &key, chosen, options, move |s, id| {
                s.set_character_cells("knows", at, &[("person", id)])
            });
            let theirs = if self.scene.people.iter().any(|row| row.id == chosen) {
                self.cell("They feel", "knows", at, "theirs")
            } else if chosen.is_empty() {
                el()
            } else {
                paper::support(&self.k, "The player decides").font(shell::sans(&self.k, 14.0))
            };
            part = part.child(self.list_row(
                "knows",
                at,
                vec![
                    who,
                    self.cell("Is", "knows", at, "tie"),
                    self.cell("Feels", "knows", at, "feels"),
                    theirs,
                ],
            ));
        }
        part = part.child(self.add("Person", "knows", &[("person", "")]));
        if self.person.relationships.trim().is_empty() {
            return part;
        }
        part.child(self.held(
            "Notes on ties",
            "relationships",
            true,
            "One on each line. A row above says more than a note, and gives each side its own feeling.",
        ))
    }

    /// Lines of the notes that name somebody with no row yet, but those declined.
    fn offers(&self) -> Vec<(String, Vec<String>)> {
        let Ok(brief) = self.brief.as_ref() else {
            return Vec::new();
        };
        let me = &self.person.id;
        let asked = |other: &String| {
            let pair = (me.clone(), other.clone());
            !self.s.declined_links.contains(&pair)
        };
        brief
            .unlinked
            .iter()
            .map(|(line, others)| {
                let others: Vec<String> = others.iter().filter(|id| asked(id)).cloned().collect();
                (line.clone(), others)
            })
            .filter(|(_, others)| !others.is_empty())
            .collect()
    }

    fn known_places(&self, part: El, layer: &mut Vec<El>) -> El {
        let rows = self.rows("known_places");
        let mapped = self
            .brief
            .as_ref()
            .as_ref()
            .map_or(&[][..], |brief| &brief.mapped);
        let mapped = mapped.iter().filter(|(id, _)| {
            !rows
                .iter()
                .any(|row| cell(row, "place") == id && row.contains_key("how"))
        });
        let mapped: Vec<_> = mapped.collect();
        let mut part = part.child(self.note(
            "{they} know{s} {their} home and the open places next to it without you adding them.",
        ));
        if !mapped.is_empty() || !rows.is_empty() {
            part = part.child(self.headings(&["Place", "How well", "What {they} think{s} of it"]));
        }
        for (id, home) in mapped {
            let how = if *home {
                "Home, from the map"
            } else {
                "Next door, from the map"
            };
            part = part.child(self.wide_row(vec![
                paper::support(&self.k, &self.place_name(id)),
                paper::support(&self.k, how),
                self.input("What they think", place_key(id)),
            ]));
        }
        for (at, held) in rows.iter().enumerate() {
            if !held.contains_key("how") {
                continue;
            }
            let how = [
                pair("well", "Knows it well"),
                pair("been", "Has been there"),
                pair("heard", "Has heard of it"),
                pair("never", "Knows nothing of it"),
            ];
            let spot = self.choice(
                layer,
                "Place",
                "known_places",
                at,
                "place",
                self.place_options(),
            );
            let well = self.choice(layer, "How well", "known_places", at, "how", how.into());
            let thinks = self.cell("What they think", "known_places", at, "note");
            part = part.child(self.list_row("known_places", at, vec![spot, well, thinks]));
        }
        part.child(self.add("Place", "known_places", &[("place", ""), ("how", "well")]))
    }

    /// The adventure's facts to choose from, after the choice of none of them.
    fn facts_or(&self, none: &str) -> Vec<(String, String)> {
        let mut facts = vec![pair("", &self.say.say(none))];
        facts.extend(self.scene.facts.iter().map(|fact| {
            let words = fact.text.trim();
            pair(
                &fact.id,
                if words.is_empty() {
                    "A fact with no words"
                } else {
                    words
                },
            )
        }));
        facts
    }

    /// What they hold to until something in the story ends it.
    fn orders(&self, part: El, layer: &mut Vec<El>) -> El {
        let mut part = part;
        let orders = self.rows("orders");
        if !orders.is_empty() {
            part =
                part.child(self.headings(&["Order", "{they} keep{s} to it until a player knows"]));
        }
        for at in 0..orders.len() {
            let facts = self.facts_or("Nothing. It always holds.");
            let order = self.cell("Order", "orders", at, "text");
            let ends = self.choice(layer, "Holds until", "orders", at, "ends", facts);
            part = part.child(self.list_row("orders", at, vec![order, ends]));
        }
        part.child(self.add("Order", "orders", &[("text", "")]))
    }

    fn kept(&self, part: El, layer: &mut Vec<El>) -> El {
        let mut part = part.child(
            self.note("Players hear a secret only once one of them has learned what it waits for."),
        );
        let secrets = self.rows("secrets");
        if !secrets.is_empty() {
            part = part.child(self.headings(&[
                "Secret",
                "{they} tell{s} it when a player knows",
                "If asked before that",
            ]));
        }
        for at in 0..secrets.len() {
            let facts = self.facts_or("Nothing. {They} never tell{s} it.");
            let secret = self.cell("Secret", "secrets", at, "text");
            let needs = self.choice(layer, "Tells it when", "secrets", at, "needs", facts);
            let until = self.cell("If asked before that", "secrets", at, "until");
            part = part.child(self.list_row("secrets", at, vec![secret, needs, until]));
        }
        part = part.child(self.add("Secret", "secrets", &[("text", "")]));

        let things = self.rows("hidden_things");
        part = part
            .child(
                text(self.say.say("Things only {they} know{s} about"))
                    .font(shell::serif(&self.k, 22.0))
                    .color(paper::ink())
                    .wrap()
                    .w_full()
                    .pt(10.0),
            )
            .child(self.note(
                "{they} see{s} what the players see. Add what they can’t see and {they} can, or know{s} of.",
            ));
        if !things.is_empty() {
            part = part.child(self.headings(&["Thing", "Where", "Note"]));
        }
        for (at, held) in things.iter().enumerate() {
            let thing = if held.contains_key("name") {
                self.cell("Thing", "hidden_things", at, "name")
            } else {
                let mut items = vec![pair("", "Choose…")];
                items.extend(
                    self.scene
                        .items
                        .iter()
                        .map(|item| pair(&item.id, &item.name)),
                );
                self.choice(layer, "Thing", "hidden_things", at, "item", items)
            };
            let mut spots = vec![
                pair("carried", &format!("In {} pocket", self.say.0[2])),
                pair("behind", "Behind the player"),
                pair("stored", "Stored somewhere"),
            ];
            let places = self.scene.places.iter();
            spots.extend(places.map(|place| {
                (
                    format!("stored {}", place.id),
                    format!("Stored at {}", place.name),
                )
            }));
            let now = match (cell(held, "where"), cell(held, "at")) {
                ("stored", at) if !at.is_empty() => format!("stored {at}"),
                (kept, _) => kept.to_string(),
            };
            let spot = self.pick(
                layer,
                "Where",
                &cell_key("hidden_things", at, "where"),
                &now,
                spots,
                move |s, chosen| {
                    let (kept, place) = chosen.split_once(' ').unwrap_or((chosen, ""));
                    let cells = [("where", kept), ("at", place)];
                    s.set_character_cells("hidden_things", at, &cells);
                },
            );
            let note = self.cell("Note", "hidden_things", at, "note");
            part = part.child(self.list_row("hidden_things", at, vec![thing, spot, note]));
        }
        let add = |label, key: &'static str| {
            self.add(label, "hidden_things", &[(key, ""), ("where", "carried")])
        };
        part.child(
            row()
                .gap(10.0)
                .flex_wrap()
                .child(add("Item", "item"))
                .child(add("Something else", "name")),
        )
    }

    fn rows(&self, list: &str) -> &[SheetRow] {
        self.person.sheet.rows.get(list).map_or(&[], Vec::as_slice)
    }

    fn place_name(&self, id: &str) -> String {
        let place = self.scene.places.iter().find(|place| place.id == id);
        place.map_or(String::new(), |place| place.name.clone())
    }

    fn person_name(&self, id: &str) -> String {
        let person = self.scene.people.iter().find(|row| row.id == id);
        person.map_or(id.to_string(), |person| person.name.clone())
    }

    fn place_options(&self) -> Vec<(String, String)> {
        let places = self
            .scene
            .places
            .iter()
            .map(|place| pair(&place.id, &place.name));
        std::iter::once(pair("", "Choose…")).chain(places).collect()
    }

    fn note(&self, words: &str) -> El {
        paper::support(&self.k, &self.say.say(words)).w_full()
    }

    /// A row that turns into a column where the page is narrow.
    fn wide(&self) -> El {
        if self.narrow { col() } else { row() }.w_full().min_w(0.0)
    }

    /// Fields beside each other, all as wide.
    fn across(&self, fields: Vec<El>) -> El {
        let fields = fields.into_iter().map(|field| match self.narrow {
            true => field.w_full(),
            false => col().w(0.0).grow(1.0).min_w(0.0).child(field.w_full()),
        });
        self.wide().gap(20.0).items_start().children(fields)
    }

    fn wide_row(&self, mut cells: Vec<El>) -> El {
        // The room that the remove button takes in the rows that have one.
        cells.push(el());
        self.cells(cells)
    }

    fn list_row(&self, list: &'static str, at: usize, mut cells: Vec<El>) -> El {
        cells.push(shell::icon_action_ghost(
            &self.k,
            &icons::TRASH,
            "Remove this row",
            format!("remove-{list}-{at}"),
            move |s: &mut Studio| s.remove_character_row(list, at),
        ));
        self.cells(cells).key(format!("row-{list}-{at}"))
    }

    fn cells(&self, mut cells: Vec<El>) -> El {
        let last = cells.pop().unwrap_or_else(el);
        let cells = cells.into_iter().map(|field| match self.narrow {
            true => field.w_full(),
            false => col().w(0.0).grow(1.0).min_w(0.0).child(field.w_full()),
        });
        let end = row().w(36.0).min_w(36.0).justify_end().child(last);
        let line = self.wide().gap(10.0).children(cells).child(end);
        match self.narrow {
            true => line.items_start(),
            false => line.center_y(),
        }
    }

    fn headings(&self, names: &[&str]) -> El {
        if self.narrow {
            return el();
        }
        let names = names.iter().map(|name| self.label(&self.say.say(name)));
        self.wide_row(names.collect())
    }

    fn label(&self, words: &str) -> El {
        text(words.to_owned())
            .font(self.k.ty.ui_medium)
            .color(paper::ink())
            .wrap()
            .min_w(0.0)
    }

    fn titled(&self, label: &str, control: El) -> El {
        self.under(label, "", control)
    }

    fn places(&self, layer: &mut Vec<El>, label: &str, key: &'static str) -> El {
        let mut options = self.place_options();
        options[0] = pair("", "Nowhere yet");
        self.titled(
            label,
            select_bare(
                &self.k,
                self.s,
                layer,
                label,
                key,
                &self.person.place,
                options,
                move |s, id| s.set_draft(key, id),
            ),
        )
    }

    fn choice(
        &self,
        layer: &mut Vec<El>,
        label: &str,
        list: &'static str,
        at: usize,
        field: &'static str,
        options: Vec<(String, String)>,
    ) -> El {
        let now = self.rows(list).get(at).map_or("", |row| cell(row, field));
        self.pick(
            layer,
            label,
            &cell_key(list, at, field),
            now,
            options,
            move |s, id| s.set_character_cells(list, at, &[(field, id)]),
        )
    }

    /// A row choice. Wide pages name the columns above; a narrow page has no headings.
    fn pick(
        &self,
        layer: &mut Vec<El>,
        label: &str,
        id: &str,
        current: &str,
        options: Vec<(String, String)>,
        choose: impl Fn(&mut Studio, &str) + Clone + 'static,
    ) -> El {
        if self.narrow {
            select(&self.k, self.s, layer, label, id, current, options, choose)
        } else {
            select_bare(&self.k, self.s, layer, label, id, current, options, choose)
        }
    }

    fn cell(&self, label: &str, list: &str, at: usize, field: &str) -> El {
        self.input(label, cell_key(list, at, field))
    }

    /// A line of text without a label above it, for the rows of a list.
    fn input(&self, label: &str, key: String) -> El {
        let Some(edit) = self.s.drafts.get(&key) else {
            return el();
        };
        let write = key.clone();
        TextInput::new(edit)
            .label(label)
            // The headings above the columns are not drawn on a narrow page.
            .placeholder(if self.narrow { label } else { "" })
            .width(None)
            .on_edit(move |s: &mut Studio| s.draft_mut(&write))
            .on_change(|s: &mut Studio, _| s.commit_selection())
            .build(&self.k)
            .key(key)
    }

    fn line(&self, label: &str, field: &str, help: &str) -> El {
        self.words(label, word_key(field), None, help)
    }

    fn area(&self, label: &str, field: &str, help: &str) -> El {
        self.words(label, word_key(field), Some(3), help)
    }

    /// A field that people had before the sheet.
    fn held(&self, label: &str, key: &str, long: bool, help: &str) -> El {
        self.words(label, key.into(), long.then_some(3), help)
    }

    fn words(&self, label: &str, key: String, rows: Option<usize>, help: &str) -> El {
        let label = self.say.say(label);
        let Some(edit) = self.s.drafts.get(&key) else {
            return el();
        };
        let write = key.clone();
        let control = match rows {
            Some(rows) => TextArea::new(edit)
                .label(label.clone())
                .width(None)
                .rows(rows as _)
                .on_edit(move |s: &mut Studio| s.draft_mut(&write))
                .on_change(|s: &mut Studio, _| s.commit_selection())
                .build(&self.k),
            None => TextInput::new(edit)
                .label(label.clone())
                .placeholder(match key.as_str() {
                    "who.aliases" => "With commas between",
                    "who.pronouns" => "Such as she/her",
                    _ => "",
                })
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&write))
                .on_change(|s: &mut Studio, _| s.commit_selection())
                .build(&self.k),
        };
        self.under(&label, help, control.key(key))
    }

    /// A control below its label, and below what the author should know of it.
    fn under(&self, label: &str, help: &str, control: El) -> El {
        let mut field = col().w_full().min_w(0.0).gap(6.0).child(self.label(label));
        if !help.is_empty() {
            let help = self.say.say(help);
            field = field.child(paper::support(&self.k, &help).font(shell::sans(&self.k, 14.0)));
        }
        field.child(control)
    }

    fn add(&self, label: &str, list: &'static str, cells: &[(&'static str, &'static str)]) -> El {
        let cells = cells.to_vec();
        let first = cells[0].0;
        let button = Button::new(format!("+ {label}"))
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| s.add_character_row(list, &cells))
            .build(&self.k)
            .key(format!("add-{list}-{first}"));
        row().child(button)
    }
}

fn cell<'a>(row: &'a SheetRow, field: &str) -> &'a str {
    row.get(field).map_or("", String::as_str)
}

/// The panel beside the sheet, from the same graph that play reads.
pub(super) fn panel(s: &Studio, k: &Kit, scene: &Scenario, person: &Person) -> El {
    let say = Say::of(person);
    let mut panel = col().w_full().gap(14.0);
    let place = scene.places.iter().find(|place| place.id == person.place);
    let Some(place) = place else {
        return panel.child(shell::prose(
            k,
            &format!("Say where {} is usually found to see this.", person.name),
        ));
    };
    let told = brief_of(scene, &person.id);
    let brief = match told.as_ref() {
        Ok(brief) => brief,
        Err(problem) => return panel.child(shell::prose(k, problem)),
    };
    panel = panel.child(shell::prose(
        k,
        &say.say(&format!(
            "If a player spoke to {{them}} at the start of the adventure, in {}. The AI GM is given the sheet and this.",
            place.name
        )),
    ));
    for part in &brief.parts {
        let (title, lines, none) = match part {
            Part::Sees(lines) => ("{they} see{s}", lines, "Nobody else is there."),
            Part::Talks(lines) => ("{they} talk{s} like this", lines, "No voice written yet."),
            Part::MayName(lines) => ("{they} may name", lines, "Nobody and nowhere."),
            Part::MaySay(lines) => ("{they} may say", lines, "Nothing to tell yet."),
            Part::KeepsBack(lines) => ("{they} keep{s} back", lines, "Nothing."),
        };
        let mut block = col()
            .w_full()
            .gap(6.0)
            .pt(12.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], shell::cream().alpha(0.14))
            .child(shell::kicker(k, &say.say(title)));
        for line in lines {
            block = block.child(shell::prose(k, line).color(shell::bone()));
        }
        if lines.is_empty() {
            block = block.child(shell::prose(k, none));
        }
        panel = panel.child(block);
    }
    let _ = s;
    panel.key("character-panel")
}

/// The brief for the scenario as it stands in the editor. It is made again only
/// after a change.
fn brief_of(scene: &Scenario, person: &str) -> Rc<Result<Brief, String>> {
    type Held = Option<(u64, Rc<Result<Brief, String>>)>;
    thread_local! {
        static HELD: RefCell<Held> = const { RefCell::new(None) };
    }
    let mut hasher = DefaultHasher::new();
    person.hash(&mut hasher);
    serde_json::to_string(scene)
        .unwrap_or_default()
        .hash(&mut hasher);
    let mark = hasher.finish();
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        if let Some((_, brief)) = held.as_ref().filter(|(at, _)| *at == mark) {
            return brief.clone();
        }
        let made = crate::catalog::drafted(scene).map(|document| brief(&document, person));
        let made = Rc::new(made);
        *held = Some((mark, made.clone()));
        made
    })
}
