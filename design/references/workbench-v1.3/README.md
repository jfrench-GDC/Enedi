# v1.3 workbench

`index.html` is the approved authoring workbench. It is one self-contained file. Open it in a browser. The same screens are captured with an empty local draft, so the procedure screen is Look harder.

| Folder | Size | Layout |
| --- | --- | --- |
| This directory | 1440×900 | Desktop rail and inspector |
| `1080p/` | 1920×1080 | Desktop rail and inspector |
| `4k/` | 3840×2160 | Desktop rail and inspector |
| `360x800/` | 360×800 | Phone. The rail is the menu, and the inspector stays closed |
| `390x844/` | 390×844 | Phone, same arrangement as 360×800 |
| `844x390/` | 844×390 | Phone landscape. The menu stays, and the inspector returns as a column |
| `768x1024/` | 768×1024 | iPad portrait. The rail is the menu, and the inspector stays closed |
| `1024x768/` | 1024×768 | iPad landscape. A narrow rail and the inspector |
| `820x1180/` | 820×1180 | iPad and iPad Air portrait. The menu stays, and the inspector is a column |
| `1180x820/` | 1180×820 | iPad and iPad Air landscape. A narrow rail and the inspector |
| `1024x1366/` | 1024×1366 | iPad Pro 12.9 portrait. A narrow rail and the inspector |
| `1366x1024/` | 1366×1024 | iPad Pro 12.9 landscape. Desktop rail and inspector |

Each size has the same filenames. Portrait phones are under the 550px rule, so the page is one column.

The loaded example is Dicebound. That sample is not a new product requirement. What a rule must do still comes from `docs/acceptance/requirements.yaml`. This file decides how authoring is arranged.

The rail is four groups:

| Group | Screens |
| --- | --- |
| Ruleset | Overview, Engine, Engine values |
| Design | Characters, Kit, World, Table Designer, Book |
| GM material | Scenario, GM desk |
| Verification | Try It, Review |

| Capture | What it shows |
| --- | --- |
| `overview.png` | Ruleset overview, counts, and the five starting tasks |
| `engine.png` | Procedure catalogue |
| `procedure.png` | Look harder, with Compare (step 5) selected and the inspector open |
| `nested-step.png` | Bind a character, a reference step rather than an operation |
| `engine-values.png` | Engine values |
| `character.png` | Character editor |
| `kit.png` | Kit |
| `world.png` | World |
| `table.png` | Table Designer |
| `book.png` | Book |
| `scenario.png` | Scenario |
| `gm-desk.png` | GM desk |
| `try-it.png` | Try It |
| `review.png` | Review |

Desktop chrome is a 220px rail, a paper centre, and an inspector from 315px to 388px. Those measurements are recorded in `design/DESIGN.md`. The marketing site remains the public visual identity. Current Studio is the regression reference.
