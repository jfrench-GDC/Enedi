# Mnestic / Cozo licence note (engineering)

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

**Status:** eng-facing inventory for desktop dual-write evaluation — **not** a legal opinion.  
**Related:** [open-questions O-012](open-questions.md), [design-graph-memory.md](design-graph-memory.md), [decision-log D-002b](decision-log.md)

This note records what we import, what licence metadata ships with the installed package, and what is **not** approved. Store cutover stays blocked until a real legal review.

## Posture for desktop dual-write

- **SQLite (`StateStore`) remains the engine source of truth.** Mnestic is a mirror for Datalog evidence packs and NPC ceilings (D-002b).
- Dual-write on desktop is an **evaluation** path only. Shipping a Mnestic-backed production store, bundling wheels into a product, or cutting over away from SQLite is **not** approved by this note.
- MPL-2.0 is a weak-copyleft licence. Engineering should assume file-level obligations may apply to modified MPL-covered source; exact product implications need counsel, not this doc.
- **Do not claim legal clearance** from parity tests, this inventory, or O-012 progress alone.

## Dependency inventory (checked against the eval env)

Inventory taken from the machine used for dual-write tests (`pip show` / import / site-packages). Re-check before any release packaging.

| Package | Version seen | Declared licence | Imported by DM? | Notes |
| --- | --- | --- | --- | --- |
| `mnestic` | 0.20.0 | **MPL-2.0** (`License: MPL-2.0`; classifier *Mozilla Public License 2.0*) | **Yes** — `from mnestic import CozoDbPy` in `engine/dmcore/mnestic_store.py` | PyPI / GitHub describe it as a maintained CozoDB fork for agentic memory. Wheel ships a native `mnestic.abi3.so`; no separate LICENSE file was present next to the package modules in site-packages (metadata only). |
| `cozo` / `pycozo` / `cozo-embedded` | — | — | **No** | Not installed / not importable in the eval env. DM does not depend on the upstream Cozo Python packages by name. |

`mnestic` declares **no** `Requires-Dist` Python dependencies. Runtime surface used by the engine is the in-process binding (`CozoDbPy` engines `"mem"` / `"sqlite"`). Soft no-op when the import fails.

Upstream CozoDB is also historically MPL-2.0; Mnestic’s README states it is **not** the official CozoDB and points at the fork repo for provenance. Treat that as attribution context, not a second dependency line item until counsel maps fork → product obligations.

## What remains open (O-012)

| Item | State |
| --- | --- |
| Eng licence **note** (this file) | Filed |
| Real **legal review** (MPL-2.0 + shipping/mobile/cutover) | **Still open** |
| Desktop incremental sync | Landed separately under O-012 / graph P3 |
| Mobile bindings / background resume | Still open |
| Store cutover (Mnestic as SoT) | **Not approved** |

## Re-check commands

```bash
pip show mnestic
python -c "from mnestic import CozoDbPy; import mnestic; print(mnestic.__file__)"
```
