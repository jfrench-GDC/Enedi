# Engine host

During the transition in [the full Rust roadmap](../docs/plan.md), Python hosts persistence, the table server, integration, and legacy execution. It is not a second authority for a campaign pinned to Rust.

Read `docs/ownership.md` before moving a decision across the boundary. A row stays until its regression passes with the Python caller deleted and no campaign still pins `executor: python`.

## Rules that bind this tree

- The engine validates and records mutations. A rejected action leaves the campaign unchanged (`engine/README.md`).
- New supported procedure campaigns pin Rust. Played progress with no pin stays on Python. Do not silently re-pin an old save.
- Live `StateStore` and `Archive` open one Rust connection through `NativeStore` and `NativeArchive`. A missing native store cannot open a live campaign or archive file. A live native connection refuses Python SQL writes. Campaign import writes through the Rust store. Python SQLite remains only for `:memory:` when that module is absent. `core/src/store.rs` opens schema 4, migrates an older file up to that schema, and commits campaign snapshots, graph deletions, receipts, replay entries, and command identity on that handle. An optional `GraphMirror` dual-writes after that commit; a missing or failing mirror never changes the SQLite result. The live host opens a Rust SQLite graph sidecar as the production mirror. Play evidence walks the committed campaign in Rust. A lagging mirror does not decide what a person may hear. Keep one writer. A failed save reloads the last committed campaign, and another campaign in the same store stays as it was. An outstanding choice, its receipt, its replay entry, and its command identity commit with that campaign. A crash after the campaign write, the receipt, or the identity row leaves the previous campaign. A retry of the same receipt commits once, and a duplicate receipt is refused. An open write transaction holds the store so a second connection waits. An unknown newer schema is refused and left alone. A backup copies the last committed snapshot and does not commit an open turn. A refused action leaves the campaign unchanged.
- `dmcore.session_host` is the Rust presence gate for a saved campaign. A second connection reads that save. A command with no attached session is refused and the save is unchanged. The live table server, the CLI, and the GM desk ask this gate before they write a command. An attached procedure command is applied by the native host. A host receipt is published with the campaign commit. A retry before that commit applies again. A retry after that commit returns the stored outcome. A refused procedure command leaves the save unchanged. A catalog command stays on the Python host after the presence check. Presence is restored from the campaign file. The GM desk asks Rust for the prompt after the table connection is attached. Player payloads omit GM secrets.
- `dmcore.content_import` is the host adapter for the Rust YAML and JSON reader. CLI `--rust-import` and `load_scenario` ask that reader and print or raise its diagnostics. A refusal imports nothing. `Scenario.from_dict` then builds the campaign from that document. It does not fill kit rows from `template_id`, and it does not invent a missing title, ruleset, or display name. Pack classification and PDF text extraction also go through that core. Python still writes pack scenarios, then the Rust reader decides whether the written file can be imported.
- Provider parse, intent, HTTP chat, speech grounding, audio and portrait shelves, voice clip checks, and assist gates ask the Rust core when it is installed. A provider error or cancel leaves the campaign unchanged. `--manual` still runs a complete human-led game with no model. Sherpa decode stays a host library until a Rust recogniser is wired.
- Player and GM desks attach a command id before the request. The same id is idempotent. A missing id is a separate submission.
- Dice faces are supplied by the host when Rust returns `waiting_roll`. The seated Python host checkpoints physical draws and the roller position on that saved pause. A continuation must consume the saved draws in order before asking for new ones. The checkpoint does not commit gameplay, publish faces, or free the command id. It is cleared with the final outcome and receipt. A direct `system_check`, `attack`, `apply_damage`, `react`, `quorum_move`, `roll_round`, `strike`, `spend_face_point`, `use_ability`, `look`, `improvise`, `study_mark`, `recall_mark`, or procedure `kernel_action` on a live campaign uses that same seated command path.
- Catalog rulesets (`book.built_in`) and scenarios (`scenario.built_in`) are read-only. Edits go through a copy. Credits stay structured: see `.cursor/rules/shop-metadata-ui.mdc`.
- Unsupported mechanics produce an actionable diagnostic. They do not fail open into a partial write.

## Authoring content

Ship playable behaviour in `engine/rulesets/` and `engine/scenarios/` when that is what the table runs. Studio must be able to produce the same shape. A YAML or JSON edit that the editor cannot round-trip is unfinished.

Golden tapes live with the procedure runner. Update them by recording, then check both executors when a shared resolution changes.

## Web table

`engine/dmcore/web/` is the player and GM browser. Behavioural parity with Studio is tracked in `docs/studio-parity.md`. Paint for new web UI follows `design/DESIGN.md`. The token sheet inside `engine/dmcore/web/DESIGN.md` describes the retired navy and brass theme.

## M2.0 host boundary

Follow the [neutrality amendment](../docs/tdd-v1.3-m2-neutrality.md). Send trusted scene facts and typed inputs. Never derive costs, skill defaults or effects from an identifier. Test a fabricated target, a target hidden since projection, and unrelated games sharing resource keys. Keep the native evaluator disabled on a negative routing test and require an explicit failure. Never repin old saves.
