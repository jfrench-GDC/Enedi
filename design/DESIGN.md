# Enedi visual identity

The product should feel like one illustrated rulebook wherever you are in it: a tabletop game-design studio with the usability of a professional creative application.

## Voice

The brand line is **Human-authored. System-driven. Player-shaped.** Use it when a surface needs to say what Enedi is. The founding statement and the creative principles are in `README.md`.

Copy names the author's work, the rules that decide outcomes, and what players discover. AI supports play inside that frame. It is not the identity of the product. Set the line in IM Fell English, the headline face. Do not reset it in small caps and then uppercase it.

**The marketing site in light mode is the brand reference.** `site/index.html` loads with `body.press`. Tokens, type, and assets below are taken from that page and from `site/assets/enedi/`. Studio already uses the same ink, bone, and oxblood. It does not yet use the light paper page as its working ground.

## Which source wins

| Source | Standing |
| --- | --- |
| `site/index.html` `body.press`, `site/sections.css`, `site/page.css` | Canonical public light surface |
| `site/assets/enedi/` | Canonical marks, woodcuts, dice, and illustrated controls |
| `studio/src/shell.rs` and `studio/src/paper.rs` | Canonical native tokens. Dark chrome, paper reading column |
| `brand/enedi/` | Current mark kit: stone, wordmark, lockup. Same drawings as `site/assets/enedi/` |
| `studio/assets/icons/compact/enedi-mark.svg` | The stone Studio paints beside the name |
| `design/system/` | Pattern catalogue and generated tokens. Identity stays in this file. Behaviour stays in `docs/acceptance/requirements.yaml`. Entries under `tokens.proposal` are not shipped requirements |
| `site/sketch-gothic.html` | Exploration. Not the system |
| `site/assets/enedi/brand/icon.svg` | Favicon. Copied from `brand/enedi/icon.svg`, the standing-stone app icon |

When a hex in older Studio call sites still says navy or gold, `shell::color` remaps it onto this palette. New code passes the folk hex, or calls `ink`, `bone`, and `brass` (the function is oxblood).

## Two surfaces, one palette

Light is the public and reading surface. Dark is for play, inverted bands, and Studio chrome.

| Surface | Ground | Type | Where it ships |
| --- | --- | --- | --- |
| Light press | Bone `#F5E8D0` plus `ui/paper-speckle.png` | Ink `#181511` | Marketing page, FAQ, privacy, every Studio page except the play table |
| Dark ink | Ink `#181511` | Bone `#F5E8D0` | `.ink` bands, the playable demo, the Studio bar, menu, toolbar and inspector, the play table |

On bone, the nav is bone with a 1px ink rule. It is not a frosted navy bar.

## Colour

| Token | Hex | Use |
| --- | --- | --- |
| Ink | `#181511` | Light-surface text, rules, dark grounds |
| Ink deep | `#100E0C` | Studio plates under ink |
| Ink raise | `#2A2622` | Studio borders and raised dark plates |
| Bone | `#F5E8D0` | Paper, light text on ink |
| Bone 2 | `#FBF3E4` | A card sitting on bone |
| Oxblood | `#851F1B` | The only brand accent: rules, links, primary action, focus |
| Muted, on bone | `#5C5348` | Secondary copy on paper |
| Muted, on ink | `#C9BBA8` | Secondary type on Studio ink plates (`shell::muted`) |
| Dark kicker | `#C4AA88` | Kickers inside a marketing `.ink` band |
| Reading ink | `#2B2119` | Body type on the Book column (`paper::ink`) |
| Reading soft | `#715F4D` | Secondary type on the Book column |
| Success, warning, danger, focus | `design/tokens.yaml` | Text and focus, one pair per surface |

Oxblood is the accent and the primary action fill. Bone `#F5E8D0` on oxblood is 7.85:1. Oxblood as text on ink is 1.91:1, so it is not a text colour on the dark chrome. Focus on ink is bone. Success, warning, and danger each have an on-paper colour and an on-ink colour in `design/tokens.yaml`. `#3d7a52`, `#C6A15A`, and `#c44a3a` fail AA on at least one of the two surfaces. `tools/quality/contrast.py` rejects a pair under 4.5:1. `#C6A15A` remains a fill that `folk_hex` remaps to oxblood, not a warning text colour.

## Layout targets

Authoring chrome follows `design/references/workbench-v1.3/index.html`.

| Element | Workbench |
| --- | --- |
| Desktop frame | 84px bar, 212px menu while a ruleset or a scenario is open, fluid centre, inspector `clamp(315px, 25vw, 388px)` |
| Top of the frame | The logo and the open project's name sit level with the page title. In a Mac window its three buttons take the corner and the logo comes under them |
| At 1100px and below | The menu is 176px |
| At 1200px and below | 296px inspector |
| At 1020px and below | The rail becomes the menu. The inspector column is 314px |
| Narrow window | The inspector is a drawer, `min(93vw, 360px)` |
| Buttons | `min-height: 36px`, 7px gap |
| Body | 17px, 18px on the wide editor |
| Titles | IM Fell. Page title `clamp(30px, 3vw, 44px)`. List titles 21px |
| Paper column | 23px padding, 19px by 17px when the window is narrow |
| Inspector | 29px by 25px padding |

One primary action per task. One inspector. Advanced settings stay closed until asked. A status is written once. Human-readable names come before identifiers.

## Typography

The wordmark is a drawing. Use `wordmark.svg` or `lockup.svg`. Do not reset “Enedi” in a webfont and call it the logo.

| Role | Face | Where |
| --- | --- | --- |
| Section titles (`h2`) and the hero duty line | Fraunces 600, IM Fell English as the fallback | Marketing site only. Later rules in `site/index.html` override the earlier Fell assignment |
| Other marketing headings, and every Studio headline | IM Fell English, weight 400 | `var(--serif)`, `shell::serif` |
| Kickers, issue numbers, navigation | IM Fell English SC | Do not also uppercase a string set in the small-caps face |
| Body, decks, buttons, dice, money, counts | Alegreya | Lining, tabular figures for odds, prices, and die results. Fell’s old-style figures are wrong for those |
| IDs and diagnostics | `ui-monospace` | Selectively |
| Handwritten notes in the demo | Caveat | `.hand` only |

Outfit, Unifraktur, and Fraunces-inside-Studio are not product faces. Studio bundles `Fraunces.ttf` and `Outfit.ttf` and does not use them for chrome.

## Marks and illustrations

Assets live in `site/assets/enedi/`.

| File | Ground it belongs on |
| --- | --- |
| `lockup.svg`, `wordmark.svg`, `mark.svg` | Bone. Fills are ink `#181511`, with an oxblood rule on the lockup and wordmark |
| `lockup-dark.svg` | Ink. Use this, or mask `mark.svg` to bone, on a dark bar |
| `hero-woodcut.svg`, `closing-stones.svg` | Light hero and close. Alt text stays on the hero stones |
| `ui/button-primary.svg`, `button-black.svg`, `button-outline.svg` | Light controls. Square, illustrated edges, no CSS radius |
| `ui/panel-frame.svg`, `card-frame.svg`, `chip-frame.svg` | Light modules |
| `ui/paper-speckle.png` | Light page texture, under a bone wash |
| `dice/d20/bone-*.svg`, `dice/d20/obsidian-*.svg` | Player die and opposition die |
| `play/`, `icons/` | Demo and desk metaphors. Use them with a text label |

Latin “Enedi” is what people read. The Sumerian source is provenance, not chrome.

## Light-page controls

Taken from `body.press`:

- Corners are square. Pills are not the default control shape.
- Primary and filled buttons use the illustrated SVG frames, bone type on ink or oxblood, minimum height 48px (52px for `.btn-primary`).
- Outline buttons use `button-outline.svg` as a border image.
- Pressed chips swap to `button-black.svg` with bone type.
- Panels and cards use the frame SVGs, not a soft shadow and a large radius.
- Focus on the information pages is a 2px oxblood outline, 3px offset (`site/page.css`).
- Links that move you onward are oxblood with an oxblood underline (`.link-go`).

## Studio layouts

One frame holds every page (D-040):

- **The bar** is the same on every page: Play, Scenarios, Rulesets, Assets, Shop, News, then Account at the foot. An admin also has Users and Review. Opening something never moves, adds or removes a place on it.
- **The menu** sits beside the bar only while a ruleset or a scenario is open. It names what is open, changes it, and lists its pages, and under the pages it lists what the open page holds: a scenario's places, people or items. Nothing lists those pages while nothing is open.
- **The toolbar** says where you are, and every step of the trail before the page is a link. It offers only what the page can do: a shelf has no Save.
- **The inspector** shows only when something is selected. A panel that tells you to pick something is left out.
- **A question** such as New ruleset is a paper dialog over the page (`shell::dialog`), not a standing panel. Escape and Cancel close it.
- **The page** is paper. Only the play table stays dark. The Play and Shop shelves and the sign-in page are still dark and move to paper next. Solid buttons are one flat colour, with no sheen or drop shadow.

Selection drives the inspector.

A common task has a short route, and `studio/src/tests/short_routes.rs` fails when a change makes one longer (D-041):

- The page's main action is one red button at the top right. On the board it is Play, which saves and sits down at the open scenario in one press.
- Something new starts from what is selected. A new place joins the selected one both ways, takes its name at once, and moves nothing that is already on the map.
- What must be chosen first is asked in a dialog: a new scenario asks for its name and ruleset, and Play asks before it replaces a saved game.
- A change can be undone. The board keeps 40 steps, with Undo and Redo in the toolbar and on the keyboard. A moved card and the About page count as steps. While a place is being named, the keyboard undoes its name.

A ruleset's menu lists its pages in the order to build them (D-042): Overview, then Actions, Numbers, Characters, Items and cards, World, Table and Rulebook, then Try it and Check. Its scenarios are listed on the Overview, and the GM desk opens with a table, so neither is a page in this menu.

- A new ruleset opens on its Overview. The Overview lists the parts in build order, each with one sentence, what is already there, and a tag: Next on the first part still to do, Optional on a part a game can do without, Ready on a part that works as it stands.
- A page with nothing on it says what the thing is and offers the one or two ways to make the first.
- Looking at a page writes nothing. World shows the shared defaults until the author changes one.
- Storage settings, internal ids and the compiler's words stay off these pages.

| Screen | Layout |
| --- | --- |
| Overview | Name, the parts in build order with the next one marked, the scenarios that play it with New scenario. A broken link comes first. What each number feeds shows once an action reads one |
| Actions | What an action is and two ways to start while there are none. Then the list with its filters, action workspace, inspector once an action is open |
| Numbers | Value library, definition, consumers, preview |
| Characters | Library, sheet preview, field inspector |
| Items and cards | Object library, definition, abilities and effects |
| World | Hierarchy, selected editor, relationships |
| Table | Component library, canvas, properties |
| Rulebook | Chapter navigation, readable page, linked mechanics |
| Try it | Starting state, execution, results, trace |
| Check | What is missing or broken, worst first, each with the page that settles it |
| Scenario | Board on paper with its lists in the menu, inspector for what is selected. About, Rules and Playtests fill the page |

The Rulebook column is a paper page: illustrated header, bone ground, reading ink. Tools stay on the dark bar, menu, toolbar, and inspector. `paper.rs` is that shared page, not a one-off per screen.

## What to refuse in new UI

- A second palette (navy `#1B2838`, gold CTAs, Outfit labels).
- A wedge-die lockup. Use `brand/enedi/`.
- Decorative type on dense controls, IDs, or die results.
- Cards, badges, and nested frames that do not name a real object or action.
- Large empty heroes inside a working editor.
- Colour as the only signal of success, warning, or danger.
- An illustrated asset with no accessible name when it conveys state.

## Spacing

Marketing uses the scale in `site/sections.css`: `--sp-1` 0.25rem through `--sp-7` 3.25rem. Studio control padding already clusters around 4, 6, 8, 12, and 16. Stay on that scale. Do not invent a one-off 10, 14, or 18.

## Accessibility target

Web surfaces aim at WCAG 2.2 AA. Native Studio follows the same interaction principles: full keyboard access, visible focus, contrast on both the bone page and the ink chrome, names on controls, and a path that is not drag-only. See `.cursor/rules/08-accessibility.mdc`.
