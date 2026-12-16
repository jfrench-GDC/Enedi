# Enedi mark kit

The standing stone is the mark. Latin **Enedi** is what people read. The line is **Human-authored. System-driven. Player-shaped.** The founding statement is in the repository `README.md`. Colour, type, and which drawing belongs on bone or ink are in `design/DESIGN.md`.

The site serves the same drawings from `site/assets/enedi/`. `icon.svg` is the favicon source. `python3 site/sync_vendor.py` copies it to `site/assets/enedi/brand/icon.svg`.

## Colour

| Token | Hex | Role |
| --- | --- | --- |
| Ink | `#181511` | Mark and wordmark on bone. Dark grounds |
| Bone | `#F5E8D0` | Mark and wordmark on ink. Paper |
| Oxblood | `#851F1B` | The rule under the wordmark. The only accent |

## Files

| File | Ground | Use |
| --- | --- | --- |
| `mark.svg` | Bone | Stone only. Ink `#181511` |
| `app-icon.svg` | Bone | Stone with the cut openings. Same ink |
| `icon.svg` | Browser tab | The app icon, vendored as the site favicon |
| `wordmark.svg` | Bone | The drawn word Enedi, with the oxblood rule. Do not reset the name in a font |
| `lockup.svg` | Bone | Stone, wordmark, and the oxblood rule |
| `lockup-dark.svg` | Ink | The same lockup in bone `#F5E8D0`, oxblood rule unchanged |

The wedge-die sheets are gone. Studio paints the mark from `studio/assets/icons/compact/enedi-mark.svg`.
