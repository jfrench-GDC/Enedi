"""Frozen graph speech / event ontology (O-021).

Single source of truth for node kinds, edge relations, utterance/event fields,
and pack provenance keys that ``sync_quorum`` / ``protocol_pack`` emit today.
Additions require an explicit ontology bump — do not invent kinds in packs/tests.

See ``docs/design-graph-memory.md`` (Frozen P3+) and ``docs/open-questions.md`` O-021.
"""
from __future__ import annotations

# --- Version (bump when adding published kinds/relations/fields) ---
ONTOLOGY_VERSION = "2026-12-03"

# --- World / structural entity kinds (scenario + index_world) ---
WORLD_NODE_KINDS = frozenset({
    "location",
    "feature",
    "object",
    "npc",
    "enemy",
    "pc",
    "meta",  # bridge: __quorum__
})

# --- Protocol / play / speech projection kinds (sync_quorum replace set) ---
PROTOCOL_NODE_KINDS = frozenset({
    "ledger_fact",
    "warrant",
    "frame_digest",
    "quorum_pulse",
    "event",
    "utterance",
})

# Union of kinds the graph may carry for dual-write / pack projection.
PUBLISHED_NODE_KINDS = WORLD_NODE_KINDS | PROTOCOL_NODE_KINDS

# --- Structural edges (index_world / sync_perception) ---
STRUCTURAL_EDGE_RELATIONS = frozenset({
    "has_feature",
    "located_at",
    "placed_on",
    "sealed_in",
    "holds",
    "knows",
})

# --- Protocol / play / speech edges (sync_quorum replace set) ---
PROTOCOL_EDGE_RELATIONS = frozenset({
    "cites",
    "on_frame",
    "sealed",
    "ledger_of",
    "frame_of",
    "pulse_of",
    "in_pulse",
    "acted",
    "targets",
    "said",
    "grounds",
})

PUBLISHED_EDGE_RELATIONS = STRUCTURAL_EDGE_RELATIONS | PROTOCOL_EDGE_RELATIONS

# Engine event types projected as rich ``event`` nodes (P0 Quorum play).
PLAY_EVENT_TYPES = frozenset({"quorum_move"})

# Stable id prefixes for projected nodes (do not rename in a breaking way).
NODE_ID_PREFIXES = {
    "ledger_fact": "qledger:",
    "warrant": "qwarrant:",
    "frame_digest": "qdigest:",
    "quorum_pulse": "qpulse:",
    "event": "qev:",
    "utterance": ("utt:", "qutt:"),  # serve may use utt:; sync accepts both
}

# Fields written onto projected ``event`` entity data.
EVENT_NODE_FIELDS = frozenset({
    "event_id",
    "type",
    "move",
    "actor",
    "pulse",
    "ts",
    "source",
})

# Fields written onto projected ``utterance`` entity data.
UTTERANCE_NODE_FIELDS = frozenset({
    "utterance_id",
    "role",
    "who",
    "text",
    "ts",
    "source",
})

# Campaign ``utterances[]`` row keys (speech capture / resume).
UTTERANCE_ROW_FIELDS = frozenset({
    "id",
    "role",
    "who",
    "text",
    "ts",
})

# Pack provenance dict keys (protocol_pack / _pack_provenance).
PROVENANCE_KEYS = frozenset({
    "campaign_id",
    "scenario_id",
    "source",
    "node_id",
    "event_id",
    "utterance_id",
    "at",
})

# Allowed provenance ``source`` values.
PROVENANCE_SOURCES = frozenset({
    "scenario",
    "engine",
    "speech",
    "gm",
})

# ``entries[].kind`` values emitted by protocol_pack (excluding freeform).
PACK_ENTRY_KINDS = frozenset({
    "section",
    "warrant",
    "ledger_fact",
    "seal",
    "challenge",
    "event",
    "utterance",
})


def published() -> dict:
    """Frozen lists for docs, editors, and tests."""
    return {
        "ontology_version": ONTOLOGY_VERSION,
        "world_node_kinds": sorted(WORLD_NODE_KINDS),
        "protocol_node_kinds": sorted(PROTOCOL_NODE_KINDS),
        "node_kinds": sorted(PUBLISHED_NODE_KINDS),
        "structural_edge_relations": sorted(STRUCTURAL_EDGE_RELATIONS),
        "protocol_edge_relations": sorted(PROTOCOL_EDGE_RELATIONS),
        "edge_relations": sorted(PUBLISHED_EDGE_RELATIONS),
        "play_event_types": sorted(PLAY_EVENT_TYPES),
        "event_node_fields": sorted(EVENT_NODE_FIELDS),
        "utterance_node_fields": sorted(UTTERANCE_NODE_FIELDS),
        "utterance_row_fields": sorted(UTTERANCE_ROW_FIELDS),
        "provenance_keys": sorted(PROVENANCE_KEYS),
        "provenance_sources": sorted(PROVENANCE_SOURCES),
        "pack_entry_kinds": sorted(PACK_ENTRY_KINDS),
    }


def assert_projection_subset(campaign) -> None:
    """Raise AssertionError if projected kinds/relations fall outside the freeze.

    Intended for tests after propose/cite/seal + utterance sync paths.
    World structural kinds may coexist; only protocol projection + edge
    vocabulary is checked against published sets.
    """
    for ent in campaign.entities.values():
        kind = str(ent.kind or "")
        if kind in PROTOCOL_NODE_KINDS:
            continue
        if kind in WORLD_NODE_KINDS:
            continue
        raise AssertionError(
            f"unpublished node kind {kind!r} on entity {ent.id!r} "
            f"(ontology {ONTOLOGY_VERSION})"
        )
    for edge in campaign.edges:
        rel = str(edge.relation or "")
        if rel not in PUBLISHED_EDGE_RELATIONS:
            raise AssertionError(
                f"unpublished edge relation {rel!r} "
                f"({edge.src!r} → {edge.dst!r}; ontology {ONTOLOGY_VERSION})"
            )
    for ent in campaign.entities.values():
        if ent.kind != "event":
            continue
        etype = str((ent.data or {}).get("type") or "")
        if etype and etype not in PLAY_EVENT_TYPES:
            raise AssertionError(
                f"unpublished play event type {etype!r} on {ent.id!r}"
            )
