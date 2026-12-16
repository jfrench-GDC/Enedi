# Player design system

**Retired palette.** New web and Studio paint follows `design/DESIGN.md`: the marketing light press (bone `#F5E8D0`, ink `#181511`, oxblood `#851F1B`) and the standing-stone assets in `site/assets/enedi/`. The tokens below are the previous navy, brass, Fraunces, and Outfit theme. Do not extend them.

Carbon-style **role tokens** from that previous theme: ink, bone, brass, Fraunces, and Outfit.
Applies to the player controller (`index.html`, `tokens.css`, `ui.css`), Library (`app.html`), Join (`join.html`), and GM (`gm.html`). Rules (`rules.html`) and the scenario editor (`editor.html`) use the same palette in their own sheets.

Character portraits: PC/NPC `portrait` (filename under `scenario.portraits` or an `http(s)` URL), served at `/portrait/…`, editable in the scenario editor Characters page and NPC inspector. Create and You sheet reserve a portrait frame (image or monogram).

Rules editor chrome and `shell.css` are out of scope until a later pass.

## Theme terms (Carbon)

| Term | Definition |
|------|------------|
| **Theme** | A set of values assigned to tokens (today: one TE-dark theme). |
| **Token** | A stable, role-based CSS custom property (e.g. `--text-secondary`). Names never change between themes. |
| **Role** | How a token is used (label color, page background, interactive accent). Roles stay fixed. |
| **Value** | The concrete style for this theme (`#C6A15A`, `8px`, …). |

Change appearance by swapping values under `:root` or `html[data-theme="…"]` — do not rename tokens or restyle components one-off.

Reference model: [Carbon themes overview](https://www.carbondesignsystem.com/building-blocks/foundations/themes/overview).

## Aesthetic (Enedi)

- Ink ground (`#121A24` / `#1B2838`), bone type, **brass** for CTAs and active marks. Same values as Studio `shell.rs` and the marketing site.
- **Hard modules**: small radii (`0`–`8px`). Soft `18px` cards and multi-layer shadows are out.
- Technical **uppercase labels** (kickers) with tracking; body stays serif for prose.
- Tight density; spacing from the scale only.
- Motion: one or two intentional pulses (wait pill, active tab) — no glow stacks.

## Color tokens

| Token | Role | TE-dark value |
|-------|------|---------------|
| `--background` | Page ground | `#121A24` |
| `--layer-01` | Raised surface / rail | `#1B2838` |
| `--layer-02` | Nested surface | `#243447` |
| `--field-01` | Input / field fill | `#1B2838` |
| `--text-primary` | Primary type | `#E8DCC8` |
| `--text-secondary` | Secondary / muted | `#C4B7A4` |
| `--text-helper` | Quiet meta | `#8A9AAB` |
| `--text-on-layer` | Type on bone modules | `#121A24` |
| `--text-secondary-on-layer` | Muted on bone | `#5C6B7C` |
| `--border-subtle` | Hairline dividers | `rgba(232,220,200,.16)` |
| `--border-strong` | Strong edges / frames | `rgba(232,220,200,.32)` |
| `--border-interactive` | Focus / active edge | `rgba(198,161,90,.70)` |
| `--icon-primary` | Icons | `#E8DCC8` |
| `--interactive` | Accent / CTA / mine | `#C6A15A` |
| `--interactive-ink` | Type on interactive | `#121A24` |
| `--support-error` | Danger / omen | `#c44a3a` |
| `--support-info` | Cool meter (mind) | `#3d6f9a` |
| `--support-success` | Positive | `#3d7a52` |
| `--layer-inverse` | Cream holdable module | `#f4ecdd` |

Legacy aliases (`--bg`, `--cream`, `--gold`, …) map to these roles in `tokens.css` so older rules keep resolving.

## Spacing scale (4px base)

Use when padding, margin, or gap a component. Do not invent `10px` / `14px` / `18px`.

| Token | Value |
|-------|-------|
| `--space-01` | `2px` |
| `--space-02` | `4px` |
| `--space-03` | `6px` |
| `--space-04` | `8px` |
| `--space-05` | `12px` |
| `--space-06` | `16px` |
| `--space-07` | `24px` |
| `--space-08` | `32px` |

Map old literals: `10→08/05`, `14→05/06`, `18→06/07`.

## Radius

| Token | Value | Use |
|-------|-------|-----|
| `--radius-none` | `0` | Brutal flush |
| `--radius-sm` | `2px` | Micro |
| `--radius-md` | `4px` | Controls, frames |
| `--radius-lg` | `8px` | Modules, inputs |
| `--radius-pill` | `999px` | Pills only (seats, thinkpill, true chips) |

## Typography

| Token | Role | Spec |
|-------|------|------|
| `--font-sans` | UI / labels | Outfit |
| `--font-serif` | Story / prose | Fraunces |
| `--font-gothic` | Rare ornament | Unifraktur… |
| `--type-label-size` | Kicker | `.66rem` |
| `--type-label-track` | Kicker tracking | `.12em` |
| `--type-ui-size` | Controls | `.84rem` |
| `--type-body-size` | Prose | `1.05rem` (body also `17px` root) |
| `--type-title-size` | Panel titles | `1.15rem` |
| `--type-display-size` | Hero name | `1.7rem` |
| `--type-label` | Shorthand font | weight + size + sans |
| `--type-ui` | Shorthand | … |
| `--type-body` | Shorthand | … |

Labels: uppercase + `--type-label-track`. Prose: serif, never forced uppercase.

## Border width

| Token | Value |
|-------|-------|
| `--border-width` | `1px` |
| `--border-width-strong` | `2px` |

## Runtime layout

| Token | Set by | Role |
|-------|--------|------|
| `--playbar` | `fitPlaybar()` in `index.html` | Bottom inset for You / playbar clearance |

## Layout primitives

Defined in `tokens.css`. Prefer these over one-off flex recipes.

### `.stack` / `.stack-xs|sm|md|lg`

Vertical column; `gap` from the spacing scale.

- `stack-xs` → `--space-02`
- `stack-sm` → `--space-03`
- `stack` / `stack-md` → `--space-05`
- `stack-lg` → `--space-06`

Use for panel bodies, place brief, journal panes.

### `.cluster` / `.cluster-xs|sm|md`

Horizontal wrapping row; aligned center; gap from scale.

Use for party seats, chip rows, header actions.

### `.rail`

Column flex chrome for desk sidebar (`#rail`, `#rail-nav`). Full height, min-width 0 children.

### `.band`

Full-width horizontal strip with token horizontal padding — header / place-brief.

### `.frame`

Hard module: `--layer-01` (or inverse), `--border-strong`, `--radius-md`. Optional `.frame-inverse` for cream holdables.

## Density & composition rules

1. First viewport: brand/place, one title, short meta, one CTA cluster — no stat strips in the header.
2. No soft hero cards; holdables use `.frame-inverse` with hard radius.
3. Touch targets ≥ `--space-08` (32px) min-height where interactive; prefer 40–44px for primary actions.
4. Phone: header is a `.band` + `.cluster`; seat-fighting chrome (Edit / view-tag) stays hidden. Library lives in the overflow menu so players can leave the table.
5. Lists of long lines use single-column `.stack-list`, not two-column `.ratings`.

## Theming later

Ship the Enedi theme now. A second theme is a value block only:

```css
html[data-theme="enedi"] { /* current :root values */ }
html[data-theme="ink"] { /* alternate values, same token names */ }
```

Components keep `var(--text-secondary)` etc. Never branch on theme name inside widgets.

## File map

| File | Owns |
|------|------|
| `DESIGN.md` | This contract |
| `tokens.css` | Token values + primitives |
| `ui.css` | Shared widgets (player + GM) on tokens |
| `index.html` | Player chrome / layout; links `tokens.css` then `ui.css` |
