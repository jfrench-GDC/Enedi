"""Mnestic mirror of the campaign graph (dual-write; SQLite stays engine SoT).

Stores entities, edges, facts, and denormalized location / knowledge lines so
Datalog evidence packs and NPC speech ceilings can be queried without reading
the Python walk. Import failure is soft: callers get a no-op mirror.

Routine saves prefer ``sync_campaign`` (incremental put + delete of removed
keys). ``replace_campaign`` remains the wipe/rewrite fallback for first sync,
force, or corrupt mirrors.
"""
from __future__ import annotations

import json
import logging
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from .state import Campaign

log = logging.getLogger(__name__)

_SCHEMA = """
:create dm_meta {
    campaign: String,
    =>
    current_location: String
}
:create dm_entity {
    campaign: String,
    id: String,
    =>
    kind: String,
    name: String,
    loc: String,
    threat: Bool,
    alive: Bool,
    data: String
}
:create dm_edge {
    campaign: String,
    src: String,
    dst: String,
    relation: String,
    =>
    data: String
}
:create dm_fact {
    campaign: String,
    id: String,
    =>
    kind: String,
    text: String
}
:create dm_fact_known {
    campaign: String,
    fact: String,
    who: String
}
:create dm_feature {
    campaign: String,
    id: String,
    =>
    hidden: Bool
}
:create dm_knowledge {
    campaign: String,
    npc: String,
    ord: Int,
    =>
    text: String
}
:create dm_event {
    campaign: String,
    id: String,
    =>
    type: String,
    ts: String,
    payload: String
}
:create dm_utterance {
    campaign: String,
    id: String,
    =>
    role: String,
    who: String,
    text: String,
    ts: String
}
"""


def mnestic_available() -> bool:
    try:
        from mnestic import CozoDbPy  # noqa: F401
        return True
    except Exception:
        return False


def open_mirror(path: str | None = None) -> "MnesticMirror":
    """Open a mirror. ``None`` / ``:memory:`` → in-memory; else sqlite file path."""
    if not mnestic_available():
        log.warning("mnestic not installed; graph mirror is a no-op")
        return MnesticMirror(None)
    try:
        from mnestic import CozoDbPy
        if not path or path in (":memory:", "mem"):
            db = CozoDbPy("mem", "", "{}")
        else:
            db = CozoDbPy("sqlite", path, "{}")
        return MnesticMirror(db)
    except Exception as exc:
        log.warning("mnestic open failed (%s); graph mirror is a no-op", exc)
        return MnesticMirror(None)


class MnesticMirror:
    """Dual-write target. SQLite remains authoritative for the engine."""

    def __init__(self, db) -> None:
        self.db = db
        self.ok = db is not None
        # "noop" | "replace" | "incremental" — last sync_campaign / replace outcome.
        self.last_sync_mode = "noop"
        self.replace_count = 0
        self.incremental_count = 0
        if self.ok:
            self._ensure_schema()

    def close(self) -> None:
        db = self.db
        self.db = None
        self.ok = False
        if db is not None:
            try:
                db.close()
            except Exception:
                pass

    def backup_to(self, path: str) -> bool:
        """Flush a durable sidecar copy via Cozo's backup API. False if no-op."""
        if not self.ok or self.db is None:
            return False
        self.db.backup(path)
        return True

    def _run(self, script: str, params: dict | None = None):
        if not self.ok:
            return {"headers": [], "rows": []}
        return self.db.run_script(script, params or {}, False)

    def _ensure_schema(self) -> None:
        # Each :create is independent; ignore "already exists".
        for block in _SCHEMA.strip().split(":create"):
            block = block.strip()
            if not block:
                continue
            try:
                self._run(":create " + block)
            except Exception as exc:
                msg = str(exc).lower()
                if "already" in msg or "exists" in msg or "name_conflict" in msg:
                    continue
                # Cozo uses eval::* codes for conflicts — keep going if relation lives.
                try:
                    self._run("?[n] := *dm_meta{campaign: n}")
                except Exception:
                    log.warning("mnestic schema step failed: %s", exc)

    def sync_campaign(self, campaign: "Campaign", *, force: bool = False) -> str:
        """Dual-write ``campaign`` into the mirror; prefer incremental when possible.

        Returns the mode used: ``noop``, ``replace``, or ``incremental``. Soft
        no-op when Mnestic is missing. Falls back to ``replace_campaign`` on
        first sync, ``force=True``, or incremental failure (treat as corrupt).
        """
        if not self.ok or campaign is None:
            self.last_sync_mode = "noop"
            return "noop"
        first = not self._has_campaign(campaign.id)
        if force or first:
            self.replace_campaign(campaign)
            return self.last_sync_mode
        try:
            self._sync_incremental(campaign)
            self.last_sync_mode = "incremental"
            self.incremental_count += 1
            return "incremental"
        except Exception as exc:
            log.warning(
                "mnestic incremental sync failed for %s (%s); falling back to replace",
                campaign.id, exc,
            )
            self.replace_campaign(campaign)
            return self.last_sync_mode

    def replace_campaign(self, campaign: "Campaign") -> None:
        """Replace all mirrored rows for this campaign from the live Campaign.

        Wipe is fail-closed: if any relation wipe fails, leave the prior mirror
        intact rather than mixing stale rows with a partial rewrite.
        """
        if not self.ok or campaign is None:
            self.last_sync_mode = "noop"
            return
        cid = campaign.id
        if not self._wipe(cid):
            log.warning("mnestic wipe incomplete for %s; leaving prior mirror", cid)
            self.last_sync_mode = "noop"
            return
        rows = _campaign_mirror_rows(campaign)
        self._put_mirror_rows(rows)
        self.last_sync_mode = "replace"
        self.replace_count += 1

    def _sync_incremental(self, campaign: "Campaign") -> None:
        """Put current rows and delete mirror keys no longer present in SQLite SoT."""
        rows = _campaign_mirror_rows(campaign)
        cid = campaign.id
        # Desired key sets (without campaign prefix — campaign is always cid).
        want_entities = {r[1] for r in rows["entity"]}
        want_features = {r[1] for r in rows["feature"]}
        want_knowledge = {(r[1], r[2]) for r in rows["knowledge"]}
        want_edges = {(r[1], r[2], r[3]) for r in rows["edge"]}
        want_facts = {r[1] for r in rows["fact"]}
        want_known = {(r[1], r[2]) for r in rows["fact_known"]}
        want_events = {r[1] for r in rows["event"] if r[1]}
        want_utts = {r[1] for r in rows["utterance"] if r[1]}

        have_entities = self._key_set(cid, "dm_entity", "id")
        have_features = self._key_set(cid, "dm_feature", "id")
        have_knowledge = self._key_pairs(cid, "dm_knowledge", "npc", "ord")
        have_edges = self._edge_keys(cid)
        have_facts = self._key_set(cid, "dm_fact", "id")
        have_known = self._key_pairs(cid, "dm_fact_known", "fact", "who")
        have_events = self._key_set(cid, "dm_event", "id")
        have_utts = self._key_set(cid, "dm_utterance", "id")

        self._put_mirror_rows(rows)

        gone_entities = have_entities - want_entities
        if gone_entities:
            self._rm_rows(
                "dm_entity", "campaign, id", "campaign, id",
                [[cid, i] for i in gone_entities],
            )
        gone_features = have_features - want_features
        if gone_features:
            self._rm_rows(
                "dm_feature", "campaign, id", "campaign, id",
                [[cid, i] for i in gone_features],
            )
        gone_knowledge = have_knowledge - want_knowledge
        if gone_knowledge:
            self._rm_rows(
                "dm_knowledge", "campaign, npc, ord", "campaign, npc, ord",
                [[cid, npc, ord_] for npc, ord_ in gone_knowledge],
            )
        gone_edges = have_edges - want_edges
        if gone_edges:
            self._rm_rows(
                "dm_edge", "campaign, src, dst, relation",
                "campaign, src, dst, relation",
                [[cid, src, dst, rel] for src, dst, rel in gone_edges],
            )
        gone_facts = have_facts - want_facts
        if gone_facts:
            self._rm_rows(
                "dm_fact", "campaign, id", "campaign, id",
                [[cid, i] for i in gone_facts],
            )
        gone_known = have_known - want_known
        if gone_known:
            self._rm_rows(
                "dm_fact_known", "campaign, fact, who", "campaign, fact, who",
                [[cid, fact, who] for fact, who in gone_known],
            )
        gone_events = have_events - want_events
        if gone_events:
            self._rm_rows(
                "dm_event", "campaign, id", "campaign, id",
                [[cid, i] for i in gone_events],
            )
        gone_utts = have_utts - want_utts
        if gone_utts:
            self._rm_rows(
                "dm_utterance", "campaign, id", "campaign, id",
                [[cid, i] for i in gone_utts],
            )

    def _has_campaign(self, campaign_id: str) -> bool:
        try:
            out = self._run(
                """?[loc] := *dm_meta{campaign: $cid, current_location: loc}""",
                {"cid": campaign_id},
            )
            return bool(out.get("rows"))
        except Exception:
            return False

    def _key_set(self, campaign_id: str, relation: str, col: str) -> set[str]:
        out = self._run(
            f"?[{col}] := *{relation}{{campaign: $cid, {col}}}",
            {"cid": campaign_id},
        )
        return {str(r[0]) for r in (out.get("rows") or []) if r and r[0]}

    def _key_pairs(
        self, campaign_id: str, relation: str, a: str, b: str,
    ) -> set[tuple[Any, Any]]:
        out = self._run(
            f"?[{a}, {b}] := *{relation}{{campaign: $cid, {a}, {b}}}",
            {"cid": campaign_id},
        )
        pairs: set[tuple[Any, Any]] = set()
        for r in out.get("rows") or []:
            if not r or len(r) < 2:
                continue
            left, right = r[0], r[1]
            if a == "ord" or b == "ord":
                # ord is Int in schema; normalise for set compare with Python ints.
                if b == "ord":
                    right = int(right)
                if a == "ord":
                    left = int(left)
            pairs.add((str(left) if a != "ord" else left,
                       str(right) if b != "ord" else right))
        return pairs

    def _edge_keys(self, campaign_id: str) -> set[tuple[str, str, str]]:
        out = self._run(
            """?[src, dst, relation] := *dm_edge{campaign: $cid, src, dst, relation}""",
            {"cid": campaign_id},
        )
        return {
            (str(r[0]), str(r[1]), str(r[2]))
            for r in (out.get("rows") or [])
            if r and len(r) >= 3
        }

    def _put_mirror_rows(self, rows: dict[str, list]) -> None:
        cid, loc = rows["meta"]
        self._run(
            """?[campaign, current_location] <- [[$cid, $loc]]
               :put dm_meta {campaign => current_location}""",
            {"cid": cid, "loc": loc},
        )
        if rows["entity"]:
            self._put_rows(
                "dm_entity",
                "campaign, id, kind, name, loc, threat, alive, data",
                "campaign, id => kind, name, loc, threat, alive, data",
                rows["entity"],
            )
        if rows["feature"]:
            self._put_rows(
                "dm_feature",
                "campaign, id, hidden",
                "campaign, id => hidden",
                rows["feature"],
            )
        if rows["knowledge"]:
            self._put_rows(
                "dm_knowledge",
                "campaign, npc, ord, text",
                "campaign, npc, ord => text",
                rows["knowledge"],
            )
        if rows["edge"]:
            self._put_rows(
                "dm_edge",
                "campaign, src, dst, relation, data",
                "campaign, src, dst, relation => data",
                rows["edge"],
            )
        if rows["fact"]:
            self._put_rows(
                "dm_fact",
                "campaign, id, kind, text",
                "campaign, id => kind, text",
                rows["fact"],
            )
        if rows["fact_known"]:
            self._put_rows(
                "dm_fact_known",
                "campaign, fact, who",
                "campaign, fact, who",
                rows["fact_known"],
            )
        if rows["event"]:
            self._put_rows(
                "dm_event",
                "campaign, id, type, ts, payload",
                "campaign, id => type, ts, payload",
                rows["event"],
            )
        if rows["utterance"]:
            self._put_rows(
                "dm_utterance",
                "campaign, id, role, who, text, ts",
                "campaign, id => role, who, text, ts",
                rows["utterance"],
            )

    def record_utterance(self, campaign_id: str, utterance: dict) -> None:
        """Append one speech line to the mirror (and optionally campaign.utterances)."""
        if not self.ok or not utterance:
            return
        row = [
            campaign_id,
            str(utterance.get("id") or ""),
            str(utterance.get("role") or ""),
            str(utterance.get("who") or ""),
            str(utterance.get("text") or "")[:2000],
            str(utterance.get("ts") or ""),
        ]
        self._put_rows(
            "dm_utterance",
            "campaign, id, role, who, text, ts",
            "campaign, id => role, who, text, ts",
            [row],
        )

    def quorum_warrant_ids(self, campaign_id: str) -> set[str]:
        """Entity ids with kind warrant for this campaign (projection nodes)."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[id] := *dm_entity{campaign: $cid, id, kind: "warrant"}""",
                {"cid": campaign_id},
            )
            rows = out.get("rows") or []
            return {str(r[0]) for r in rows if r}
        except Exception:
            return set()

    def frame_warrant_ids(self, campaign_id: str) -> set[str]:
        """Warrant ids on the Frame (``on_frame`` from ``__quorum__`` only)."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[id] := *dm_edge{campaign: $cid, src: "__quorum__", dst: id, relation: "on_frame"},
                           *dm_entity{campaign: $cid, id, kind: "warrant"}""",
                {"cid": campaign_id},
            )
            return {str(r[0]) for r in (out.get("rows") or []) if r}
        except Exception:
            return set()

    def protocol_event_entity_ids(self, campaign_id: str, last_n: int = 10) -> list[str]:
        """Recent projected play-event entity ids (``qev:…``), newest last."""
        if not self.ok:
            return []
        try:
            out = self._run(
                """?[id] := *dm_entity{campaign: $cid, id, kind: "event"}""",
                {"cid": campaign_id},
            )
            ids = [str(r[0]) for r in (out.get("rows") or []) if r]
        except Exception:
            return []
        n = max(0, int(last_n))
        return ids[-n:] if n else []

    def event_ids(self, campaign_id: str, type: str | None = None) -> set[str]:
        """Mirrored ``dm_event`` ids, optionally filtered by engine event type."""
        if not self.ok:
            return set()
        try:
            if type:
                out = self._run(
                    """?[id] := *dm_event{campaign: $cid, id, type: $ty}""",
                    {"cid": campaign_id, "ty": type},
                )
            else:
                out = self._run(
                    """?[id] := *dm_event{campaign: $cid, id}""",
                    {"cid": campaign_id},
                )
            return {str(r[0]) for r in (out.get("rows") or []) if r}
        except Exception:
            return set()

    def play_event_entity_ids(self, campaign_id: str) -> set[str]:
        """Projected graph event entity ids (kind ``event``, e.g. ``qev:…``)."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[id] := *dm_entity{campaign: $cid, id, kind: "event"}""",
                {"cid": campaign_id},
            )
            return {str(r[0]) for r in (out.get("rows") or []) if r}
        except Exception:
            return set()

    def edge_pairs(self, campaign_id: str, relation: str) -> set[tuple[str, str]]:
        """``(src, dst)`` pairs for a relation on this campaign."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[src, dst] := *dm_edge{campaign: $cid, src, dst, relation: $rel}""",
                {"cid": campaign_id, "rel": relation},
            )
            return {(str(r[0]), str(r[1])) for r in (out.get("rows") or []) if r and len(r) >= 2}
        except Exception:
            return set()

    def utterance_texts(self, campaign_id: str) -> list[str]:
        if not self.ok:
            return []
        try:
            out = self._run(
                """?[text] := *dm_utterance{campaign: $cid, text}""",
                {"cid": campaign_id},
            )
            return [str(r[0]) for r in (out.get("rows") or []) if r]
        except Exception:
            return []

    def utterance_ids(self, campaign_id: str) -> set[str]:
        """Mirrored ``dm_utterance`` ids (speech provenance / resume parity)."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[id] := *dm_utterance{campaign: $cid, id}""",
                {"cid": campaign_id},
            )
            return {str(r[0]) for r in (out.get("rows") or []) if r and r[0]}
        except Exception:
            return set()

    def entity_ids_by_kind(self, campaign_id: str, kind: str) -> set[str]:
        """Mirrored ``dm_entity`` ids filtered by kind (warrant, event, …)."""
        if not self.ok:
            return set()
        try:
            out = self._run(
                """?[id] := *dm_entity{campaign: $cid, id, kind: $kind}""",
                {"cid": campaign_id, "kind": kind},
            )
            return {str(r[0]) for r in (out.get("rows") or []) if r and r[0]}
        except Exception:
            return set()

    def _put_rows(self, relation: str, head: str, put_spec: str, rows: list) -> None:
        consts = ", ".join(
            "[" + ", ".join(self._lit(v) for v in row) + "]" for row in rows
        )
        script = f"?[{head}] <- [{consts}]\n:put {relation} {{{put_spec}}}"
        self._run(script)

    def _rm_rows(self, relation: str, head: str, keys: str, rows: list) -> None:
        if not rows:
            return
        consts = ", ".join(
            "[" + ", ".join(self._lit(v) for v in row) + "]" for row in rows
        )
        script = f"?[{head}] <- [{consts}]\n:rm {relation} {{{keys}}}"
        self._run(script)

    @staticmethod
    def _lit(value) -> str:
        if isinstance(value, bool):
            return "true" if value else "false"
        if isinstance(value, int) and not isinstance(value, bool):
            return str(value)
        s = json.dumps(str(value), ensure_ascii=False)
        return s

    def _wipe(self, campaign_id: str) -> bool:
        """Remove mirrored rows for ``campaign_id``. False if any wipe failed."""
        params = {"cid": campaign_id}
        wipes = [
            ("dm_meta", "campaign", "campaign"),
            ("dm_entity", "campaign, id", "campaign, id"),
            ("dm_edge", "campaign, src, dst, relation", "campaign, src, dst, relation"),
            ("dm_fact", "campaign, id", "campaign, id"),
            ("dm_fact_known", "campaign, fact, who", "campaign, fact, who"),
            ("dm_feature", "campaign, id", "campaign, id"),
            ("dm_knowledge", "campaign, npc, ord", "campaign, npc, ord"),
            ("dm_event", "campaign, id", "campaign, id"),
            ("dm_utterance", "campaign, id", "campaign, id"),
        ]
        ok = True
        for relation, head, keys in wipes:
            try:
                self._run(
                    f"?[{head}] := *{relation}{{{head}}}, campaign = $cid\n"
                    f":rm {relation} {{{keys}}}",
                    params,
                )
            except Exception as exc:
                log.warning("mnestic wipe %s failed: %s", relation, exc)
                ok = False
        return ok

    def evidence(self, campaign_id: str, knower: str) -> set[str]:
        """Nodes reached from ``knower``, matching ``graph.evidence`` semantics."""
        if not self.ok:
            return set()
        script = """
reached[cid, who, who] := cid = $cid, who = $who
reached[cid, who, loc] := *dm_entity{campaign: cid, id: who, loc}, loc != '', cid = $cid, who = $who
reached[cid, who, fid] := *dm_fact_known{campaign: cid, fact: fid, who}, cid = $cid, who = $who
reached[cid, who, dst] := *dm_edge{campaign: cid, src: who, relation: 'knows', dst}, cid = $cid, who = $who
reached[cid, who, feat] := *dm_entity{campaign: cid, id: who, loc},
    *dm_edge{campaign: cid, src: loc, relation: 'has_feature', dst: feat},
    *dm_feature{campaign: cid, id: feat, hidden: false},
    cid = $cid, who = $who
reached[cid, who, other] := *dm_entity{campaign: cid, id: who, loc},
    *dm_entity{campaign: cid, id: other, kind: 'npc', loc},
    other != who, loc != '', cid = $cid, who = $who
reached[cid, who, other] := *dm_entity{campaign: cid, id: who, loc},
    *dm_entity{campaign: cid, id: other, kind: 'pc', loc},
    other != who, loc != '', cid = $cid, who = $who
reached[cid, who, enemy] := *dm_entity{campaign: cid, id: who, loc},
    *dm_entity{campaign: cid, id: witness, kind: 'pc', threat: true, loc},
    *dm_entity{campaign: cid, id: enemy, kind: 'enemy', loc, alive: true},
    loc != '', cid = $cid, who = $who
reached[cid, who, item] := reached[cid, who, holder],
    *dm_edge{campaign: cid, src: holder, relation: 'holds', dst: item},
    cid = $cid, who = $who
?[node] := reached[$cid, $who, node]
"""
        try:
            out = self._run(script, {"cid": campaign_id, "who": knower})
        except Exception as exc:
            log.warning("mnestic evidence failed: %s", exc)
            return set()
        return {str(row[0]) for row in (out.get("rows") or []) if row}

    def npc_may_say(self, campaign_id: str, npc_id: str) -> list[str]:
        """Authored knowledge lines plus fact texts this NPC's evidence reaches."""
        if not self.ok:
            return []
        lines: list[str] = []
        try:
            authored = self._run(
                """?[ord, text] := *dm_knowledge{campaign: $cid, npc: $npc, ord, text}
                   :order ord""",
                {"cid": campaign_id, "npc": npc_id},
            )
            for row in authored.get("rows") or []:
                text = str(row[1] if len(row) > 1 else row[0]).strip()
                if text and text not in lines:
                    lines.append(text)
        except Exception as exc:
            log.warning("mnestic knowledge read failed: %s", exc)
        reached = self.evidence(campaign_id, npc_id)
        try:
            facts = self._run(
                """?[id, text] := *dm_fact{campaign: $cid, id, text}""",
                {"cid": campaign_id},
            )
            for row in facts.get("rows") or []:
                fid, text = str(row[0]), str(row[1]).strip()
                if fid in reached and text and text not in lines:
                    lines.append(text)
        except Exception as exc:
            log.warning("mnestic fact read failed: %s", exc)
        return lines


def _campaign_mirror_rows(campaign: "Campaign") -> dict[str, list]:
    """Build put-ready row lists from a live Campaign (SQLite SoT snapshot)."""
    cid = campaign.id
    loc = str(campaign.current_location or "")
    entity_rows: list = []
    feature_rows: list = []
    knowledge_rows: list = []
    for e in campaign.entities.values():
        eloc = loc if e.kind == "pc" else str((e.data or {}).get("location") or "")
        threat = False
        if e.kind == "pc":
            scene = ((e.data or {}).get("scenes") or {}).get(loc) or {}
            threat = bool(scene.get("threat"))
        entity_rows.append([
            cid, e.id, e.kind, e.name or "", eloc, threat, bool(e.alive()),
            json.dumps(e.data or {}, ensure_ascii=False),
        ])
        if e.kind == "feature":
            feature_rows.append([cid, e.id, bool((e.data or {}).get("hidden"))])
        know = (e.data or {}).get("knowledge") or []
        if e.kind == "npc" and isinstance(know, list):
            for i, line in enumerate(know):
                text = str(line or "").strip()
                if text:
                    knowledge_rows.append([cid, e.id, i, text])
    edge_rows = [
        [cid, e.src, e.dst, e.relation, json.dumps(e.data or {}, ensure_ascii=False)]
        for e in (campaign.edges or [])
    ]
    fact_rows: list = []
    known_rows: list = []
    for f in (campaign.facts or []):
        fact_rows.append([cid, f.id, f.kind or "", f.text or ""])
        for who in (f.known_by or []):
            known_rows.append([cid, f.id, str(who)])
    event_rows = []
    for ev in (campaign.event_log or []):
        event_rows.append([
            cid,
            str(getattr(ev, "id", "") or ""),
            str(getattr(ev, "type", "") or ""),
            str(getattr(ev, "ts", "") or ""),
            json.dumps(getattr(ev, "payload", None) or {}, ensure_ascii=False),
        ])
    utt_rows = []
    for u in list(getattr(campaign, "utterances", None) or []):
        if not isinstance(u, dict):
            continue
        utt_rows.append([
            cid,
            str(u.get("id") or ""),
            str(u.get("role") or ""),
            str(u.get("who") or ""),
            str(u.get("text") or "")[:2000],
            str(u.get("ts") or ""),
        ])
    return {
        "meta": [cid, loc],
        "entity": entity_rows,
        "feature": feature_rows,
        "knowledge": knowledge_rows,
        "edge": edge_rows,
        "fact": fact_rows,
        "fact_known": known_rows,
        "event": event_rows,
        "utterance": utt_rows,
    }
