# Design: Composable Rules Kernels (TTS-without-Lua)

**Status:** design + tech plan (accepted direction — see [D-025](decision-log.md))  
**Scope:** make ruleset overlays *runnable* by composing declarative kernels instead of freeform Lua/scripts  
**Context today:** overlays are non-runnable books ([D-021](decision-log.md) / [D-022](decision-log.md)); only ids in `systems.PROFILES` execute. Quorum is the first AI-native **protocol** family ([D-024](decision-log.md)). Authors want CoC LCG–like card/icon struggle systems authored in the Rules editor.  
**Siblings:** [design-ai-authoring.md](./design-ai-authoring.md) (schema patches into kernels), [design-graph-memory.md](./design-graph-memory.md) (procedure / play-event ontology)

---

## 1. Goals and non-goals

### Goals

- Let creators assemble **playable** custom rulesets from published **kernel families** (roll, pool, spend, protocol, card/icon struggle) without writing Lua or Python.
- Keep the engine the source of truth: kernels declare *what* may happen; interpreters and/or `engines/*` modules enforce legality, dice, and state mutation.
- Make the Rules editor (`rules.html`) the place to **compose and tune** kernels — cards, costs, effects, protocol moves, struggle icons — with validation that refuses unknown verbs.
- Migrate Quorum’s hard-coded protocol into the first **protocol kernel config** so Signal Accord (and future protocol games) are data + thin dispatch, not a one-off module forever.
- Stay compatible with [engine-completeness.md](./engine-completeness.md): existing native families remain complete engines; kernels are the path for *new* and *overlay* playability.

### Non-goals

- Full Tabletop Simulator–style scripting or arbitrary user code in overlays.
- Replacing every `engines/<family>.py` with a single mega-interpreter on day one (O-020).
- Shipping a marketplace, rights clearance, or third-party kernel plugins in P0–P2.
- Letting AI invent new kernel verbs or `engine: true` custom ids ([design-ai-authoring.md](./design-ai-authoring.md) safety gates).
- GraphDB adjudicating rules — Mnestic mirrors procedures/events; SQLite/`Engine` still resolves ([design-graph-memory.md](./design-graph-memory.md)).

Invariant: **declare → validate → interpret.** Unknown verbs and effects never run.

---

## 2. Problem

Today a custom overlay saved from `rules.html` is a **book**: chapters, entries, voice, labels, rails. `profile["engine"]` is true only for ids in `PROFILES` ([D-021](decision-log.md), [D-022](decision-log.md)). Authors can describe CoC LCG–style icon struggle, FitD-like pools, or protocol moves in prose and card entries, but the desk will not execute them unless someone lands a native module under `engines/`.

Quorum proved a different shape: typed moves, Ledger, Frame, seals, Attention — a **protocol** rather than a dice family ([D-024](decision-log.md)). That shape should become the template for author-configurable protocol games, not a permanent special case.

---

## 3. Kernel families

| Kernel | Job | Author tunes | Engine must guarantee |
| --- | --- | --- | --- |
| **roll** | Map a check to a dice procedure (d20, 3d6, %, 4dF, …) | DC / TN shape, modifiers tables, crit / fumble bands | Pure resolution; no silent mutation |
| **pool** | Fresh resource each round/pulse (dice faces, tokens, Attention) | Size, refresh trigger, spend legality | Pool exists only after declared refresh; unaffordable spends refuse |
| **spend** | Costs and excess-spend bonuses | Cost dicts, caps, together-vs-separate attrs | Reject underpay; apply only published excess rules |
| **protocol** | Ordered moves + shared checkable state (Frame/Ledger/seals) | Move set, costs, win/lose predicates, role discounts | Machine-checkable cites; seals clear on revise; terminal lock/fail |
| **card / icon struggle** | Hand of cards; plays spend icons/tokens; opposed icon contest | Card plays, icon vocab, struggle steps, cures / ailments | Only in-hand plays; icon math matches published verb table |

Kernels compose. Dicebound ≈ pool + spend + roll (+ card plays). Quorum ≈ protocol + (thin) roll on Retrieve + Attention spend. A CoC LCG–like overlay ≈ card/icon struggle (+ optional roll for investigation sidelines).

---

## 4. Declarative schema (illustrative)

Schemas live beside the book overlay (same profile id). Shapes are illustrative; validators will pin exact fields in code.

### 4.1 Roll kernel

```yaml
kernels:
  roll:
    family: d20_gate          # published procedure id
    params:
      crit: { natural: 20, or_total_gte: 20 }
      partial_band: 2
      excess_spend: { per_point: 1, cap: 3, adds_to: "d20" }
```

### 4.2 Pool + spend

```yaml
kernels:
  pool:
    refresh: on_roll_round
    faces_are_stats: true
    attributes: [Brawn, Finesse, Vision, Resolve]
  spend:
    cost_model: multiset      # allows {Finesse: 1, Brawn: 1}
    reject_underpay: true
```

### 4.3 Protocol (Quorum-shaped)

```yaml
kernels:
  protocol:
    id: quorum_v1
    moves:
      - { id: propose, cost: { Attention: 1 }, clears_seals: true }
      - { id: cite, requires: [ledger_target] }
      - { id: challenge, opens: challenge, due: next_pulse }
      - { id: revise, clears_seals: true }
      - { id: retrieve, uses_kernel: roll }
      - { id: seal, binds: frame_digest }
      - { id: pass }
    state:
      frame: warrants
      ledger: facts
      seals: per_actor_digest
    win: { all_sealed_same_digest: true, open_challenges: 0 }
    lose: { drift_gte: 3 }   # example; exact predicates published
```

### 4.4 Card / icon struggle

```yaml
kernels:
  card_struggle:
    icons: [skull, elder_sign, tentacle, scroll]   # published vocab (O-023)
    hand: { draw: 5, max: 8 }
    struggle:
      steps: [commit_icons, oppose, resolve]
      compare: majority_matching
    cards:
      - id: cryptic_tome
        plays:
          - id: investigate
            cost: { scroll: 1 }
            effect: { kind: reveal_clue, n: 1 }
          - id: ward
            cost: { elder_sign: 2 }
            effect: { kind: cancel_icon, icon: tentacle }
```

Effect `kind` values must ⊆ the family’s published effect vocabulary. AI authoring and the Rules editor both refuse unknown kinds ([design-ai-authoring.md](./design-ai-authoring.md) §4–6).

---

## 5. Interpreter vs `engines/*`

Two implementation tracks (open choice tracked as [O-020](open-questions.md)):

| Track | Description | Pros | Cons |
| --- | --- | --- | --- |
| **A — Kernel interpreter** | One (or few) generic runners that execute declarative kernel configs | Overlays become runnable without new Python modules; faster author iteration | Harder to keep “exact published math” for every studied family; risk of lowest-common-denominator |
| **B — Native modules + config** | Keep `engines/<family>.py` as today; kernels supply *parameters* and card/protocol tables those modules read | Matches [engine-completeness.md](./engine-completeness.md); parity with existing tests | New games still need a module or a shared “host” engine |

**Recommended sequencing:** start with **B for Quorum** (extract config from `engines/quorum.py` into protocol schema; module remains the runner), then land a **thin shared interpreter** for card/icon struggle + pool/spend used by overlays that select those kernels. Full unification is a later decision, not a P0 blocker.

Dispatch stays on `Engine` / `system_check` / move handlers. Book entries with `runs` / engine refs stay reference-only for built-ins ([D-021](decision-log.md)).

---

## 6. Rules editor UX (`rules.html`)

Today: shelf → chapters → entry kinds (rule, resolution, stats, track, clock, card, table, bound). Saving writes a JSON overlay via `systems.save_profile` / `books.to_store`.

Target additions (without replacing the book metaphor):

1. **Kernels panel** (or chapter) — pick which kernel families this profile composes; show published params only.
2. **Verb / effect picker** — card plays and clocks choose from the kernel’s vocabulary (same list AI patches must use).
3. **Protocol board** — for protocol kernels: list moves, Ledger/Frame field defs, win/lose predicates; preview as a desk rail sketch.
4. **Struggle preview** — for card/icon: icon legend, sample hand, one dry-run struggle step (no campaign mutation).
5. **Engine badge honesty** — custom overlays show “kernels: runnable when configured” vs “book only”; never claim `engine: true` for unpublished hosts.
6. **Validate on save** — refuse unknown kernel ids, icons, effect kinds, and protocol moves (mirror scenario `CLOCK_VERBS` discipline).

AI assist fills the same fields ([design-ai-authoring.md](./design-ai-authoring.md) Phase C). Graph memory may later mirror `procedure` nodes for fired kernel moves ([design-graph-memory.md](./design-graph-memory.md) §2).

---

## 7. Quorum as first protocol config migration

**Today:** `engine/dmcore/engines/quorum.py` + profile row in `systems.PROFILES`; showcase `scenarios/signal_accord.yaml`; state on `__quorum__` ([D-024](decision-log.md)).

**Migration steps:**

1. Publish `kernels.protocol.id: quorum_v1` schema matching current moves and win/lose.
2. Load move table / costs / role discounts from profile/book overlay (defaults = today’s hard-coded values).
3. Keep `engines/quorum.py` as the interpreter for `quorum_v1` (Track B).
4. Mirror protocol events into Mnestic per graph-memory P1 ([design-graph-memory.md](./design-graph-memory.md) §4, §7).
5. Only after Signal Accord desk + tests stay green, allow a *second* protocol profile that reuses `quorum_v1` with different move costs / win predicates (proves config, not fork-by-copy).

---

## 8. Phases (P0–P3) and tests

### P0 — Schema + Quorum extraction

- Document and code-validate protocol + pool/spend/roll param shapes used by Quorum/Dicebound.
- Extract Quorum move/cost tables into loadable config; behavior unchanged.
- Rules editor: read-only Kernels panel listing composed families for built-ins.
- **Tests:** existing `test_engines` / Quorum / Dicebound suites green; config round-trip equals hard-coded defaults.

### P1 — Overlay validation + card verb gate

- Save path refuses unknown effect/icon/clock verbs.
- Card entries in overlays validated against published vocab even when not yet runnable.
- AI authoring Phase C can target the same vocab.
- **Tests:** bad overlay rejected; good Dicebound-shaped card overlay validates; Signal Accord still plays.

### P2 — Runnable card/icon struggle host

- Shared struggle interpreter (or host engine) executes a minimal LCG-like overlay end-to-end.
- Desk RHSP shows hand + icon spend; Rules editor struggle preview.
- **Tests:** fixture scenario with tiny card_struggle kernel; unaffordable play refuses; struggle resolve is deterministic under `FakeRoller` where dice appear.

### P3 — Author-composed profiles + protocol variants

- Custom profile selecting published kernels becomes desk-playable without a new `engines/<id>.py` when only those kernels are needed.
- Second protocol scenario via config variant of `quorum_v1`.
- Graph procedure nodes for kernel firings; usability scripts in [roadmap-platform.md](./roadmap-platform.md).
- **Tests:** completeness-style fixture per kernel combo; parity of Quorum config variant vs baseline moves.

Stopship: any path that executes unknown verbs, marks a book-only overlay as `engine: true`, or lets AI/patches invent kernel families.

---

## 9. Links

| Artifact | Path |
| --- | --- |
| Engine completeness contract | [engine-completeness.md](./engine-completeness.md) |
| Decisions (book, engines, Quorum, this direction) | [decision-log.md](./decision-log.md) (D-021–D-025) |
| Open: interpreter vs modules; LCG vocab | [open-questions.md](./open-questions.md) (O-020, O-023) |
| Profiles / overlays | [`engine/dmcore/systems.py`](../engine/dmcore/systems.py) |
| Book compose / entry kinds | [`engine/dmcore/book.py`](../engine/dmcore/book.py) |
| Native engines | [`engine/dmcore/engines/`](../engine/dmcore/engines/) |
| Quorum module | [`engine/dmcore/engines/quorum.py`](../engine/dmcore/engines/quorum.py) |
| Rules editor | [`engine/dmcore/web/rules.html`](../engine/dmcore/web/rules.html) |
| AI authoring (patches into kernels) | [design-ai-authoring.md](./design-ai-authoring.md) |
| Graph memory (procedures / events) | [design-graph-memory.md](./design-graph-memory.md) |
| Platform roadmap + usability | [roadmap-platform.md](./roadmap-platform.md) |

## M2.0 — Mechanical neutrality

Follow the [TDD amendment](tdd-v1.3-m2-neutrality.md). Studio owns explicit authoring and dependency inspection. Rust compiles the graph and owns offers, resolution, projections and replay. The host transports requests and persists results. Isolate legacy translations at import. Track residual exceptions in the [audit](mechanics-audit.md).
