"""Evidence packs by walking the campaign graph.

The store is the graph: entities, edges, and facts. A pack is the set of nodes
reached from a knower. A tucked object or a hidden place is reached only when an
edge says this person knows it. Narration that names a node the walk did not
reach is dropped, so a truth the graph cannot get to cannot be spoken.
"""
from __future__ import annotations

import json
import re

from .ontology import (
    PLAY_EVENT_TYPES,
    PROTOCOL_EDGE_RELATIONS,
    PROTOCOL_NODE_KINDS,
)
from .state import Edge, Entity


def _has(campaign, src: str, dst: str, relation: str) -> bool:
    return any(e.src == src and e.dst == dst and e.relation == relation
               for e in campaign.edges)


def _link(campaign, src: str, dst: str, relation: str) -> None:
    if src and dst and not _has(campaign, src, dst, relation):
        campaign.edges.append(Edge(src=src, dst=dst, relation=relation))


def feature_id(location: str, local: str) -> str:
    return f"{location}#{local}"


def index_world(campaign) -> None:
    """Structural edges for places, containment, and what people are holding.

    Idempotent. Called when a campaign is built and again when an engine opens
    one, so a save from before these edges still grows them.
    """
    for loc in list(campaign.entities.values()):
        if loc.kind != "location":
            continue
        for feat in loc.data.get("features") or []:
            if not isinstance(feat, dict):
                continue
            local = str(feat.get("id") or "").strip()
            if not local:
                continue
            fid = feature_id(loc.id, local)
            if fid not in campaign.entities:
                campaign.entities[fid] = Entity(
                    id=fid, kind="feature",
                    name=str(feat.get("name") or local),
                    data={
                        "location": loc.id,
                        "local_id": local,
                        "hidden": bool(feat.get("hidden")),
                        "text": feat.get("text") or "",
                    },
                )
            _link(campaign, loc.id, fid, "has_feature")
    for obj in list(campaign.entities.values()):
        if obj.kind != "object":
            continue
        at = obj.data.get("at")
        if at:
            _link(campaign, obj.id, str(at), "located_at")
        feature = obj.data.get("feature")
        if at and feature:
            rel = "sealed_in" if obj.data.get("tucked") else "placed_on"
            _link(campaign, obj.id, feature_id(str(at), str(feature)), rel)
        holder = obj.data.get("held_by")
        if holder:
            _link(campaign, str(holder), obj.id, "holds")
    for fact in campaign.facts:
        for who in fact.known_by or []:
            _link(campaign, str(who), fact.id, "knows")
    for ent in list(campaign.entities.values()):
        if ent.kind != "pc":
            continue
        for ref in ent.data.get("inventory") or []:
            iid = ref if isinstance(ref, str) else (ref.get("id") if isinstance(ref, dict) else None)
            if iid:
                _link(campaign, ent.id, str(iid), "holds")
                _link(campaign, ent.id, str(iid), "knows")


def refresh_object_edges(campaign, obj_id: str) -> None:
    """Reconcile located_at / holds / placed_on for one object after it moves.

    Stale containment edges would leave a taken item 'on the ground' in the
    walk, or hide it from people watching the new holder.
    """
    obj = campaign.entities.get(obj_id)
    if obj is None or obj.kind != "object":
        return
    campaign.edges = [
        e for e in campaign.edges
        if not (
            (e.src == obj_id and e.relation in ("located_at", "sealed_in", "placed_on"))
            or (e.dst == obj_id and e.relation == "holds")
        )
    ]
    at = obj.data.get("at")
    if at:
        _link(campaign, obj.id, str(at), "located_at")
        feature = obj.data.get("feature")
        if feature:
            rel = "sealed_in" if obj.data.get("tucked") else "placed_on"
            _link(campaign, obj.id, feature_id(str(at), str(feature)), rel)
    holder = obj.data.get("held_by")
    if holder:
        _link(campaign, str(holder), obj.id, "holds")


def sync_perception(campaign, knower: str) -> None:
    """Write ``knows`` edges for what this person has already perceived.

    The scene and ``known_by`` are the engine's record of a reveal. The edge is
    what a later walk follows. Writing the same edge twice is a no-op.

    NPCs standing with the PC inherit open features and publicly revealed
    objects at that place, so their surroundings stay live as the scene changes.
    """
    ent = campaign.entities.get(knower)
    if ent is None:
        return
    for fact in campaign.facts:
        if knower in (fact.known_by or []):
            _link(campaign, knower, fact.id, "knows")
    if ent.kind == "npc":
        loc = str(ent.data.get("location") or "")
        if not loc or loc == "gone":
            return
        for edge in campaign.edges:
            if edge.src != loc or edge.relation != "has_feature":
                continue
            feat = campaign.entities.get(edge.dst)
            if feat is not None and not feat.data.get("hidden"):
                _link(campaign, knower, edge.dst, "knows")
        if campaign.current_location == loc:
            for witness in campaign.entities.values():
                if witness.kind != "pc":
                    continue
                scene = (witness.data.get("scenes") or {}).get(loc) or {}
                for fid in scene.get("features") or []:
                    _link(campaign, knower, feature_id(loc, str(fid)), "knows")
                for iid in scene.get("revealed") or []:
                    _link(campaign, knower, str(iid), "knows")
        return
    if ent.kind != "pc":
        return
    loc = campaign.current_location or ""
    scene = (ent.data.get("scenes") or {}).get(loc) or {}
    for fid in scene.get("features") or []:
        _link(campaign, knower, feature_id(loc, str(fid)), "knows")
    for iid in scene.get("revealed") or []:
        _link(campaign, knower, str(iid), "knows")
    for pid in ent.data.get("known_places") or []:
        _link(campaign, knower, str(pid), "knows")
    for ref in ent.data.get("inventory") or []:
        iid = ref if isinstance(ref, str) else (ref.get("id") if isinstance(ref, dict) else None)
        if iid:
            _link(campaign, knower, str(iid), "knows")
    # Quorum: seats know Ledger facts and warrants they authored or sealed.
    for e in campaign.entities.values():
        if e.kind == "ledger_fact":
            _link(campaign, knower, e.id, "knows")
        if e.kind == "warrant" and (
            e.data.get("author") == knower
            or knower in (e.data.get("sealed_by") or [])
        ):
            _link(campaign, knower, e.id, "knows")


# Protocol / play / speech projection kinds + edges — frozen in ontology.py (O-021).
_QUORUM_NODE_KINDS = PROTOCOL_NODE_KINDS
_QUORUM_EDGE_RELS = PROTOCOL_EDGE_RELATIONS
_PLAY_EVENT_TYPES = PLAY_EVENT_TYPES


def _quorum_move_targets(payload: dict) -> list[str]:
    """Resolve warrant / ledger projection ids named in a quorum_move payload."""
    if not isinstance(payload, dict):
        return []
    out: list[str] = []
    warrant = payload.get("warrant")
    if isinstance(warrant, dict):
        wid = str(warrant.get("id") or "").strip()
        if wid:
            out.append(f"qwarrant:{wid}")
        for cite in warrant.get("cites") or []:
            cid = str(cite).strip()
            if cid:
                out.append(f"qledger:{cid}")
    wid = str(payload.get("warrant_id") or "").strip()
    if not wid:
        ch = payload.get("challenge")
        if isinstance(ch, dict):
            wid = str(ch.get("warrant") or "").strip()
    if wid:
        out.append(f"qwarrant:{wid}")
    for cite in payload.get("cites") or []:
        cid = str(cite).strip()
        if cid:
            out.append(f"qledger:{cid}")
    fact = payload.get("fact")
    if isinstance(fact, dict):
        fid = str(fact.get("id") or "").strip()
        if fid:
            out.append(f"qledger:{fid}")
    # Preserve order, drop dupes.
    seen: set[str] = set()
    ordered: list[str] = []
    for tid in out:
        if tid not in seen:
            seen.add(tid)
            ordered.append(tid)
    return ordered


def sync_quorum(campaign) -> None:
    """Materialize Quorum Frame / Ledger / seals / play events / utterances.

    SQLite ``__quorum__`` data remains authoritative; this projection lets the
    Mnestic mirror and evidence walks see warrants, cites, seals,
    ``quorum_move`` event nodes, and speech ``said`` / ``grounds`` edges
    (graph spine — docs/design-graph-memory.md).
    """
    meta = campaign.entities.get("__quorum__")
    # Drop prior projection nodes (keep __quorum__ itself).
    stale = [
        eid for eid, e in list(campaign.entities.items())
        if e.kind in _QUORUM_NODE_KINDS
    ]
    for eid in stale:
        campaign.entities.pop(eid, None)
    campaign.edges = [
        e for e in campaign.edges
        if e.relation not in _QUORUM_EDGE_RELS
        and e.src not in stale and e.dst not in stale
    ]
    if meta is None or meta.kind != "meta" or not isinstance(meta.data, dict):
        # Still project speech stubs when Quorum meta is absent.
        _sync_utterances(campaign, pulse_id=None)
        return
    state = meta.data

    for fact in state.get("ledger") or []:
        if not isinstance(fact, dict):
            continue
        fid = str(fact.get("id") or "").strip()
        if not fid:
            continue
        nid = f"qledger:{fid}"
        campaign.entities[nid] = Entity(
            id=nid, kind="ledger_fact",
            name=fid,
            data={
                "text": str(fact.get("text") or ""),
                "source": str(fact.get("source") or ""),
                "ledger_id": fid,
            },
        )
        _link(campaign, "__quorum__", nid, "ledger_of")

    runtime = campaign.runtime or {}
    check = runtime if runtime.get("kind") == "checks" else runtime.get("check") or {}
    if "frame" in (check.get("spec") or {}):
        from .frame_play import project

        digest = project(type="digest", frame=state["frame"])["digest"]
    else:
        try:
            from .engines import quorum as quorum_mod

            digest = quorum_mod.frame_digest(state.get("frame") or [])
        except Exception:
            digest = str((state.get("seals") or {}) and next(iter((state.get("seals") or {}).values()), "")) or ""

    if digest:
        did = f"qdigest:{digest}"
        campaign.entities[did] = Entity(
            id=did, kind="frame_digest", name=digest,
            data={"digest": digest, "pulse": int(state.get("pulse") or 1)},
        )
        _link(campaign, "__quorum__", did, "frame_of")

    for w in state.get("frame") or []:
        if not isinstance(w, dict):
            continue
        wid = str(w.get("id") or "").strip()
        if not wid:
            continue
        nid = f"qwarrant:{wid}"
        sealed_by = [
            pid for pid, dig in (state.get("seals") or {}).items()
            if dig == digest
        ] if digest else []
        campaign.entities[nid] = Entity(
            id=nid, kind="warrant",
            name=str(w.get("text") or wid)[:80],
            data={
                "warrant_id": wid,
                "text": str(w.get("text") or ""),
                "cites": list(w.get("cites") or []),
                "gap": bool(w.get("gap")),
                "author": str(w.get("author") or ""),
                "sealed_by": sealed_by,
            },
        )
        _link(campaign, "__quorum__", nid, "on_frame")
        if digest:
            _link(campaign, nid, f"qdigest:{digest}", "on_frame")
        for cite in w.get("cites") or []:
            cid = str(cite).strip()
            if cid:
                _link(campaign, nid, f"qledger:{cid}", "cites")
        author = str(w.get("author") or "").strip()
        if author:
            _link(campaign, author, nid, "knows")

    for pid, dig in (state.get("seals") or {}).items():
        dig = str(dig or "").strip()
        if pid and dig:
            _link(campaign, str(pid), f"qdigest:{dig}", "sealed")

    pulse = int(state.get("pulse") or 1)
    pulse_id = f"qpulse:{pulse}"
    campaign.entities[pulse_id] = Entity(
        id=pulse_id, kind="quorum_pulse", name=f"Pulse {pulse}",
        data={
            "pulse": pulse,
            "ticks": int(state.get("ticks") or 0),
            "drift": int(state.get("drift") or 0),
            "locked": bool(state.get("locked")),
            "failed": bool(state.get("failed")),
        },
    )
    _link(campaign, "__quorum__", pulse_id, "pulse_of")

    _sync_play_events(campaign)
    _sync_utterances(campaign, pulse_id=pulse_id)


def _sync_play_events(campaign) -> None:
    """Project engine ``quorum_move`` (and P0 play kinds) into event nodes/edges."""
    for ev in list(getattr(campaign, "event_log", None) or []):
        etype = str(getattr(ev, "type", "") or "")
        if etype not in _PLAY_EVENT_TYPES:
            continue
        eid = str(getattr(ev, "id", "") or "").strip()
        if not eid:
            continue
        payload = getattr(ev, "payload", None) or {}
        if not isinstance(payload, dict):
            payload = {}
        move = str(payload.get("move") or "").strip()
        actor = str(payload.get("actor") or "").strip()
        # Prefer in_pulse (act-time); payload.pulse may be post-close.
        pulse_n = int(payload.get("in_pulse") or payload.get("pulse") or 0)
        nid = f"qev:{eid}"
        campaign.entities[nid] = Entity(
            id=nid, kind="event",
            name=f"{etype}:{move}" if move else etype,
            data={
                "event_id": eid,
                "type": etype,
                "move": move,
                "actor": actor,
                "pulse": pulse_n or None,
                "ts": str(getattr(ev, "ts", "") or ""),
                "source": "engine",
            },
        )
        if actor:
            _link(campaign, actor, nid, "acted")
        if pulse_n:
            _link(campaign, nid, f"qpulse:{pulse_n}", "in_pulse")
        for tid in _quorum_move_targets(payload):
            # Target nodes may already exist from Frame/Ledger projection.
            _link(campaign, nid, tid, "targets")


def _utterance_grounds(campaign, text: str) -> list[str]:
    """Reached object/feature ids clearly named in ``text`` (skip ambiguous).

    Only multi-token or hyphenated names count — single ordinary words are too
    easy to collide. Speech alone never invents protocol facts; this only
    records post-grounding evidence links.
    """
    if not text or not str(text).strip():
        return []
    allowed: set[str] = set()
    for knower in speakers(campaign):
        allowed |= evidence(campaign, knower)
    corpus = str(text).lower()
    hits: list[str] = []
    for ent in campaign.entities.values():
        if ent.id not in allowed or ent.kind not in ("object", "feature"):
            continue
        candidates: list[str] = []
        name = str(ent.name or "").strip()
        if name and (" " in name or "-" in name):
            candidates.append(name)
        ident = (
            str(ent.data.get("local_id") or "")
            if ent.kind == "feature"
            else str(ent.id)
        )
        if ident and ("-" in ident or " " in ident):
            candidates.append(ident)
        for raw in candidates:
            pat = _phrase(raw)
            if pat is not None and pat.search(corpus):
                hits.append(ent.id)
                break
    return hits


def _sync_utterances(campaign, pulse_id: str | None) -> None:
    """Project speech rows as utterance nodes + ``said`` / optional ``grounds``."""
    for u in list(getattr(campaign, "utterances", None) or []):
        if not isinstance(u, dict):
            continue
        uid = str(u.get("id") or "").strip()
        if not uid:
            continue
        nid = uid if uid.startswith("utt:") or uid.startswith("qutt:") else f"qutt:{uid}"
        who = str(u.get("who") or u.get("seat") or "").strip()
        text = str(u.get("text") or "")
        campaign.entities[nid] = Entity(
            id=nid, kind="utterance",
            name=(text[:60] or uid),
            data={
                "utterance_id": uid,
                "role": str(u.get("role") or ""),
                "who": who,
                "text": text[:2000],
                "ts": str(u.get("ts") or ""),
                "source": "speech",
            },
        )
        if who:
            _link(campaign, who, nid, "said")
        if pulse_id:
            _link(campaign, nid, pulse_id, "in_pulse")
        for target in _utterance_grounds(campaign, text):
            _link(campaign, nid, target, "grounds")


def ground_utterance(campaign, text: str, mirror=None) -> str:
    """Apply reachability ceilings before speech enters shared memory.

    Same gate as public narration: a sentence stays only when every player
    listener can already reach it. Does not invent Ledger/Frame facts or
    ``knows`` edges — only filters text.
    """
    return ground_text(campaign, text, mirror=mirror)


def evidence(campaign, knower: str, mirror=None) -> set[str]:
    """Nodes reached by walking from ``knower``.

    Standing somewhere reaches that place, its open features, and the people
    standing there (and whatever they are visibly holding). A sealed or
    unnoticed object is reached only along a ``knows`` edge, or because this
    person's own scene already records it. A hidden feature likewise. Another
    person's private facts are not reached from here. This walk does not write.

    Slice 1 reads the committed campaign only. ``mirror`` is kept so callers
    do not change. A mirror, even one that is a step behind, does not decide
    what this person may hear. When the Rust core is installed, that walk
    runs there.
    """
    _ = mirror
    walked = _rust_evidence(campaign, knower)
    if walked is not None:
        return walked
    try:
        import enedi_core
    except ImportError:
        return _python_evidence(campaign, knower)
    raise RuntimeError("The native campaign evidence walk is missing")


def _campaign_payload(campaign) -> dict:
    if hasattr(campaign, "to_dict"):
        return campaign.to_dict()
    if isinstance(campaign, dict):
        return campaign
    raise TypeError("evidence needs a campaign document")


def _rust_evidence(campaign, knower: str) -> set[str] | None:
    try:
        import enedi_core
    except ImportError:
        return None
    walk = getattr(enedi_core, "campaign_evidence", None)
    if not callable(walk):
        raise RuntimeError("The native campaign evidence walk is missing")
    payload = json.dumps(_campaign_payload(campaign), sort_keys=True, default=str)
    return set(walk(payload, knower) or [])


def _python_evidence(campaign, knower: str) -> set[str]:
    ent = campaign.entities.get(knower)
    reached: set[str] = {knower}
    loc = None
    if ent is not None:
        if ent.kind == "pc":
            loc = campaign.current_location
        else:
            loc = ent.data.get("location") or None
    if loc:
        reached.add(str(loc))
    for fact in campaign.facts:
        if knower in (fact.known_by or []):
            reached.add(fact.id)
    for edge in campaign.edges:
        if edge.src == knower and edge.relation == "knows":
            reached.add(edge.dst)
    if ent is not None and ent.kind == "pc":
        scene = (ent.data.get("scenes") or {}).get(loc or "") or {}
        for fid in scene.get("features") or []:
            reached.add(feature_id(loc or "", str(fid)))
        for iid in scene.get("revealed") or []:
            reached.add(str(iid))
        for pid in ent.data.get("known_places") or []:
            reached.add(str(pid))
        for ref in ent.data.get("inventory") or []:
            iid = ref if isinstance(ref, str) else (
                ref.get("id") if isinstance(ref, dict) else None)
            if iid:
                reached.add(str(iid))
    if not loc:
        return reached
    for edge in campaign.edges:
        if edge.src != loc or edge.relation != "has_feature":
            continue
        feat = campaign.entities.get(edge.dst)
        if feat is None:
            continue
        if edge.dst in reached or not feat.data.get("hidden"):
            reached.add(edge.dst)
    # Anyone standing here: other NPCs and the PC(s) at this place.
    pcs_here = campaign.current_location == loc
    for other in campaign.entities.values():
        if other.id in reached:
            continue
        if other.kind == "npc" and other.data.get("location") == loc:
            reached.add(other.id)
        elif other.kind == "pc" and pcs_here:
            reached.add(other.id)
    # Public reveals: once any co-located PC has found something, people here
    # can see it too (the object is no longer private to that PC's pack alone).
    threat_here = False
    if pcs_here:
        for witness in campaign.entities.values():
            if witness.kind != "pc":
                continue
            scene = (witness.data.get("scenes") or {}).get(loc) or {}
            if scene.get("threat"):
                threat_here = True
            if ent is not None and ent.kind == "pc":
                continue
            for iid in scene.get("revealed") or []:
                reached.add(str(iid))
            for fid in scene.get("features") or []:
                reached.add(feature_id(loc, str(fid)))
    if threat_here:
        for other in campaign.entities.values():
            if other.kind != "enemy" or not other.alive():
                continue
            if other.data.get("location") == loc:
                reached.add(other.id)
    holders = set(reached)
    for edge in campaign.edges:
        if edge.relation == "holds" and edge.src in holders:
            reached.add(edge.dst)
    return reached


# Default bound for last-N protocol/play events in evidence packs (P1).
PROTOCOL_LAST_N = 10


def _on_frame_warrant_ids(campaign) -> set[str]:
    """Warrant entity ids currently on the Frame (``on_frame`` from ``__quorum__``)."""
    out: set[str] = set()
    for e in campaign.edges:
        if e.relation != "on_frame" or e.src != "__quorum__":
            continue
        ent = campaign.entities.get(e.dst)
        if ent is not None and ent.kind == "warrant":
            out.add(e.dst)
    return out


def _pack_provenance(
    campaign,
    *,
    source: str,
    node_id: str = "",
    event_id: str = "",
    utterance_id: str = "",
    at: str = "",
) -> dict:
    """Stable cite fields for a pack line / structured row (P3 / O-012 resume).

    Ids are graph-stable across save/reopen (``qev:…``, ``qutt:…``, ``qwarrant:…``).
    ``scenario_id`` is the campaign's scenario identity when present.
    """
    return {
        "campaign_id": str(getattr(campaign, "id", "") or ""),
        "scenario_id": str(getattr(campaign, "scenario_id", "") or ""),
        "source": source,
        "node_id": node_id or "",
        "event_id": event_id or "",
        "utterance_id": utterance_id or "",
        "at": at or "",
    }


def _protocol_pack_python(campaign, knower: str, *, last_n: int) -> dict:
    """Build Frame/Ledger/seal/challenge slice + last-N events from the graph + SoT."""
    ids: list[str] = []
    lines: list[str] = []
    entries: list[dict] = []
    frame_rows: list[dict] = []
    ledger_rows: list[dict] = []
    seal_rows: list[dict] = []
    challenge_rows: list[dict] = []
    event_rows: list[dict] = []
    utterance_rows: list[dict] = []

    def _section(title: str) -> None:
        lines.append(title)
        entries.append({
            "line": title,
            "kind": "section",
            "provenance": _pack_provenance(campaign, source="engine"),
        })

    def _content(line: str, kind: str, prov: dict, *, pack_id: str | None = None) -> None:
        lines.append(line)
        entries.append({"line": line, "kind": kind, "provenance": prov})
        if pack_id:
            ids.append(pack_id)

    meta = campaign.entities.get("__quorum__")
    state = meta.data if meta is not None and meta.kind == "meta" and isinstance(meta.data, dict) else None
    frame_ids = _on_frame_warrant_ids(campaign) if state is not None else set()

    # --- Frame warrants (on_frame only; never invent off-Frame warrants) ---
    cite_ledger_ids: set[str] = set()
    if frame_ids:
        _section("Quorum Frame (current warrants only):")
        for wid in sorted(frame_ids):
            ent = campaign.entities.get(wid)
            if ent is None or ent.kind != "warrant":
                continue
            text = str(ent.data.get("text") or "").strip()
            cites = [str(c).strip() for c in (ent.data.get("cites") or []) if str(c).strip()]
            for c in cites:
                cite_ledger_ids.add(f"qledger:{c}" if not str(c).startswith("qledger:") else str(c))
            gap = bool(ent.data.get("gap"))
            cite_bit = f" cites=[{', '.join(cites)}]" if cites else (" gap" if gap else "")
            line = f"  - {wid}: {text}{cite_bit}"
            prov = _pack_provenance(
                campaign, source="engine", node_id=wid,
            )
            _content(line, "warrant", prov, pack_id=wid)
            frame_rows.append({
                "id": wid,
                "warrant_id": str(ent.data.get("warrant_id") or ""),
                "text": text,
                "cites": cites,
                "gap": gap,
                "author": str(ent.data.get("author") or ""),
                "provenance": prov,
            })

    # --- Cite closure: Ledger facts cited by Frame warrants ---
    for lid in sorted(cite_ledger_ids):
        ent = campaign.entities.get(lid)
        raw_id = lid.split(":", 1)[-1]
        text = ""
        ledger_id = raw_id
        src_hint = ""
        if ent is not None and ent.kind == "ledger_fact":
            text = str(ent.data.get("text") or "").strip()
            ledger_id = str(ent.data.get("ledger_id") or raw_id)
            src_hint = str(ent.data.get("source") or "").strip()
        elif state:
            for fact in state.get("ledger") or []:
                if isinstance(fact, dict) and str(fact.get("id")) == raw_id:
                    text = str(fact.get("text") or "").strip()
                    src_hint = str(fact.get("source") or "").strip()
                    break
        if not text:
            continue
        if not ledger_rows:
            _section("Cite closure (Ledger facts cited by Frame):")
        # Seeded Ledger cites the scenario; engine/speech/gm overrides when set.
        if src_hint in ("engine", "speech", "gm"):
            source = src_hint
        else:
            source = "scenario"
        line = f"  - {lid}: {text}"
        prov = _pack_provenance(campaign, source=source, node_id=lid)
        _content(line, "ledger_fact", prov, pack_id=lid)
        ledger_rows.append({
            "id": lid, "ledger_id": ledger_id, "text": text, "provenance": prov,
        })

    # --- Seals → digest ---
    digest_ids = {
        e.id for e in campaign.entities.values() if e.kind == "frame_digest"
    }
    sealed_edges = [e for e in campaign.edges if e.relation == "sealed"]
    if sealed_edges or (state and state.get("seals")):
        _section("Seals:")
        seen_seal: set[tuple[str, str]] = set()
        for e in sealed_edges:
            key = (e.src, e.dst)
            if key in seen_seal:
                continue
            seen_seal.add(key)
            dig = e.dst
            ent = campaign.entities.get(dig)
            digest = str((ent.data if ent else {}).get("digest") or dig)
            line = f"  - {e.src} sealed → {digest}"
            prov = _pack_provenance(campaign, source="engine", node_id=dig)
            _content(line, "seal", prov, pack_id=dig)
            seal_rows.append({
                "actor": e.src, "digest_id": dig, "digest": digest, "provenance": prov,
            })
        if not sealed_edges and state:
            for actor, dig in (state.get("seals") or {}).items():
                dig = str(dig or "").strip()
                if not actor or not dig:
                    continue
                dig_id = f"qdigest:{dig}"
                line = f"  - {actor} sealed → {dig}"
                prov = _pack_provenance(campaign, source="engine", node_id=dig_id)
                _content(line, "seal", prov, pack_id=dig_id)
                seal_rows.append({
                    "actor": str(actor), "digest_id": dig_id, "digest": dig,
                    "provenance": prov,
                })

    # --- Open challenges (SoT; not invented) ---
    if state:
        for ch in state.get("challenges") or []:
            if not isinstance(ch, dict):
                continue
            wid = str(ch.get("warrant") or "").strip()
            if not wid:
                continue
            # Only surface challenges against current Frame warrants.
            nid = f"qwarrant:{wid}"
            if nid not in frame_ids and wid not in frame_ids:
                continue
            node = nid if nid in frame_ids else wid
            if not str(node).startswith("qwarrant:"):
                node = f"qwarrant:{wid}"
            row = {
                "warrant": wid,
                "by": str(ch.get("by") or ""),
                "author": str(ch.get("author") or ""),
                "due_pulse": int(ch.get("due_pulse") or 0),
                "provenance": _pack_provenance(
                    campaign, source="engine", node_id=node,
                ),
            }
            challenge_rows.append(row)
        if challenge_rows:
            _section("Open challenges:")
            for row in challenge_rows:
                due = f" due_pulse={row['due_pulse']}" if row["due_pulse"] else ""
                line = f"  - warrant {row['warrant']} by {row['by'] or '?'}{due}"
                _content(line, "challenge", row["provenance"])

    # --- Last-N play/protocol events linked to reached / Frame / pulse ---
    reached = evidence(campaign, knower, mirror=None)
    protocol_reach = set(reached) | set(frame_ids) | set(cite_ledger_ids) | set(digest_ids)
    pulse = int((state or {}).get("pulse") or 0)
    if pulse:
        protocol_reach.add(f"qpulse:{pulse}")

    event_ents = [
        e for e in campaign.entities.values()
        if e.kind == "event" and str(e.data.get("type") or "") in _PLAY_EVENT_TYPES
    ]
    # Preserve event_log order (append-only); map id → entity.
    by_eid = {str(e.data.get("event_id") or ""): e for e in event_ents}
    ordered: list = []
    for ev in list(getattr(campaign, "event_log", None) or []):
        eid = str(getattr(ev, "id", "") or "")
        ent = by_eid.get(eid)
        if ent is not None:
            ordered.append(ent)
    # Any projected events missing from log order (shouldn't happen) go last.
    seen_ev = {e.id for e in ordered}
    for e in event_ents:
        if e.id not in seen_ev:
            ordered.append(e)

    def _event_linked(ent) -> bool:
        # Actor is knower, current pulse, or targets a reached / Frame node.
        if str(ent.data.get("actor") or "") == knower:
            return True
        if pulse and int(ent.data.get("pulse") or 0) == pulse:
            return True
        targets = [e.dst for e in campaign.edges if e.src == ent.id and e.relation == "targets"]
        if not targets:
            return True  # table protocol moves without targets still count
        return any(t in protocol_reach for t in targets)

    linked = [e for e in ordered if _event_linked(e)]
    n = max(0, int(last_n))
    recent = linked[-n:] if n else []
    if recent:
        _section(f"Recent protocol events (last {len(recent)}):")
        for ent in recent:
            move = str(ent.data.get("move") or "").strip()
            actor = str(ent.data.get("actor") or "").strip()
            targets = [e.dst for e in campaign.edges if e.src == ent.id and e.relation == "targets"]
            tgt = f" → {', '.join(targets)}" if targets else ""
            label = move or str(ent.data.get("type") or "event")
            who = f" by {actor}" if actor else ""
            line = f"  - {label}{who}{tgt}"
            event_id = str(ent.data.get("event_id") or "")
            prov = _pack_provenance(
                campaign,
                source=str(ent.data.get("source") or "engine"),
                node_id=ent.id,
                event_id=event_id,
                at=str(ent.data.get("ts") or ""),
            )
            _content(line, "event", prov, pack_id=ent.id)
            event_rows.append({
                "id": ent.id,
                "event_id": event_id,
                "move": move,
                "actor": actor,
                "targets": targets,
                "pulse": ent.data.get("pulse"),
                "provenance": prov,
            })

    # --- Last-N utterances (speech provenance; bounded like events) ---
    utt_ents = [e for e in campaign.entities.values() if e.kind == "utterance"]
    by_uid = {str(e.data.get("utterance_id") or ""): e for e in utt_ents}
    utt_ordered: list = []
    for u in list(getattr(campaign, "utterances", None) or []):
        if not isinstance(u, dict):
            continue
        uid = str(u.get("id") or "").strip()
        ent = by_uid.get(uid)
        if ent is not None:
            utt_ordered.append(ent)
    seen_utt = {e.id for e in utt_ordered}
    for e in utt_ents:
        if e.id not in seen_utt:
            utt_ordered.append(e)
    recent_utt = utt_ordered[-n:] if n else []
    if recent_utt:
        _section(f"Recent utterances (last {len(recent_utt)}):")
        for ent in recent_utt:
            who = str(ent.data.get("who") or "").strip()
            text = str(ent.data.get("text") or "").strip()
            uid = str(ent.data.get("utterance_id") or "")
            speaker = f"{who}: " if who else ""
            line = f"  - {speaker}{text}" if text else f"  - {ent.id}"
            prov = _pack_provenance(
                campaign,
                source=str(ent.data.get("source") or "speech"),
                node_id=ent.id,
                utterance_id=uid,
                at=str(ent.data.get("ts") or ""),
            )
            _content(line, "utterance", prov, pack_id=ent.id)
            utterance_rows.append({
                "id": ent.id,
                "utterance_id": uid,
                "who": who,
                "text": text,
                "provenance": prov,
            })

    return {
        "ids": ids,
        "lines": lines,
        "entries": entries,
        "frame": frame_rows,
        "ledger_cites": ledger_rows,
        "seals": seal_rows,
        "challenges": challenge_rows,
        "events": event_rows,
        "utterances": utterance_rows,
    }


def protocol_pack(campaign, knower: str = "pc", *,
                  last_n: int = PROTOCOL_LAST_N, mirror=None) -> dict:
    """Bounded Quorum Frame/Ledger/seal slice + last-N protocol/play events.

    Python walk is primary (and the soft fallback when Mnestic is missing).
    When ``mirror`` is live it may supply Frame ``on_frame`` id sets; those are
    intersected so the pack never treats off-Frame warrants as Frame.

    Returns a dict: ``ids``, ``lines``, ``entries`` (line + provenance),
    ``frame``, ``ledger_cites``, ``seals``, ``challenges``, ``events``,
    ``utterances``. Provenance fields (``node_id`` / ``event_id`` /
    ``utterance_id`` / ``scenario_id``) are stable across save/reopen.
    Empty lists when Quorum/play projection is absent.
    """
    pack = _protocol_pack_python(campaign, knower, last_n=last_n)
    if mirror is None or not getattr(mirror, "ok", False):
        return pack
    try:
        mz_frame = set(mirror.frame_warrant_ids(campaign.id) or [])
    except Exception:
        return pack
    if not mz_frame:
        return pack
    kept = [w for w in pack["frame"] if w["id"] in mz_frame]
    if len(kept) == len(pack["frame"]):
        return pack
    dropped = {w["id"] for w in pack["frame"]} - {w["id"] for w in kept}
    pack["frame"] = kept
    pack["ids"] = [i for i in pack["ids"] if i not in dropped]
    # Drop Frame section lines / entries for removed warrants; keep other sections.
    rebuilt: list[str] = []
    in_frame = False
    for line in pack["lines"]:
        if line.startswith("Quorum Frame"):
            in_frame = True
            if kept:
                rebuilt.append(line)
            continue
        if in_frame:
            if line.startswith("  - "):
                if any(line.startswith(f"  - {w['id']}:") for w in kept):
                    rebuilt.append(line)
                continue
            in_frame = False
        rebuilt.append(line)
    pack["lines"] = rebuilt
    rebuilt_entries: list[dict] = []
    in_frame = False
    for entry in pack.get("entries") or []:
        kind = entry.get("kind")
        line = str(entry.get("line") or "")
        if kind == "section" and line.startswith("Quorum Frame"):
            in_frame = True
            if kept:
                rebuilt_entries.append(entry)
            continue
        if in_frame and kind == "warrant":
            node = (entry.get("provenance") or {}).get("node_id") or ""
            if node in {w["id"] for w in kept}:
                rebuilt_entries.append(entry)
            continue
        if in_frame and kind == "section":
            in_frame = False
        elif in_frame and kind != "warrant":
            in_frame = False
        rebuilt_entries.append(entry)
    pack["entries"] = rebuilt_entries
    return pack


def _format_scene_change(campaign, etype: str, payload: dict) -> str:
    """One short line for a consequential event someone here could have noticed."""
    def _name(eid) -> str:
        ent = campaign.entities.get(str(eid or ""))
        return ent.name if ent is not None else str(eid or "someone")

    actor = _name(payload.get("actor") or payload.get("entity") or payload.get("from"))
    if etype == "take":
        return f"{actor} took {_name(payload.get('item'))}."
    if etype == "item_transfer":
        return f"{_name(payload.get('item'))} moved from {actor} to {_name(payload.get('to'))}."
    if etype == "examine":
        target = payload.get("target") or payload.get("feature") or payload.get("item")
        if target:
            return f"{actor} examined {_name(target)}."
        return f"{actor} examined something here."
    if etype == "read":
        return f"{actor} read {_name(payload.get('item') or payload.get('target'))}."
    if etype in ("arrive", "move"):
        dest = payload.get("to") or payload.get("location")
        if dest:
            return f"{actor} arrived at {_name(dest)}."
        return f"{actor} moved."
    if etype == "depart":
        return f"{actor} left this place."
    if etype == "remain":
        if payload.get("captain") == "left":
            return "The skiffman cast off and left."
        if payload.get("threat"):
            return "Threat rose here."
        return ""
    if etype == "strike":
        return f"{actor} struck {_name(payload.get('target'))}."
    if etype == "damage":
        return f"{_name(payload.get('target'))} took damage."
    if etype == "death":
        return f"{_name(payload.get('entity') or payload.get('target'))} fell."
    if etype == "talk":
        other = payload.get("npc") or payload.get("to") or payload.get("target")
        if other:
            return f"{actor} spoke with {_name(other)}."
        return f"{actor} spoke here."
    if etype == "improvised":
        return f"{actor} improvised with {_name(payload.get('item'))}."
    return ""


def _recent_changes_at(campaign, loc_id: str, *, limit: int = 5) -> list[str]:
    """Recent consequential events involving this place or people standing here."""
    if not loc_id or limit <= 0:
        return []
    here: set[str] = {loc_id}
    for e in campaign.entities.values():
        if e.kind == "npc" and e.data.get("location") == loc_id:
            here.add(e.id)
        elif e.kind == "pc" and campaign.current_location == loc_id:
            here.add(e.id)
        elif e.kind == "enemy" and e.data.get("location") == loc_id:
            here.add(e.id)
    for edge in list(campaign.edges):
        if edge.relation == "located_at" and edge.dst == loc_id:
            here.add(edge.src)
        elif edge.relation == "holds" and edge.src in here:
            here.add(edge.dst)
    skip = {"glance", "look", "roll_round", "face_point_spent", "face_points_earned",
            "dice_forged", "dice_kept", "vitals_chosen", "level_up", "journal",
            "journal_review", "quorum_move"}
    out: list[str] = []
    for ev in reversed(list(campaign.event_log or [])):
        if len(out) >= limit:
            break
        etype = str(getattr(ev, "type", "") or "")
        if etype in skip:
            continue
        payload = getattr(ev, "payload", None) or {}
        if not isinstance(payload, dict):
            continue
        involved = set()
        for key in ("actor", "entity", "target", "item", "from", "to", "npc",
                    "location", "captain"):
            val = payload.get(key)
            if isinstance(val, str) and val:
                involved.add(val)
        if etype == "move" and payload.get("to") == loc_id:
            pass
        elif etype == "arrive" and payload.get("location") == loc_id:
            pass
        elif not (involved & here):
            continue
        line = _format_scene_change(campaign, etype, payload)
        if line and line not in out:
            out.append(line)
    return out


def npc_surroundings_lines(campaign, npc_id: str, mirror=None, *, recent_n: int = 5) -> list[str]:
    """What this NPC can currently perceive where they stand (live + recent changes)."""
    ent = campaign.entities.get(npc_id)
    if ent is None or ent.kind != "npc":
        return []
    loc_id = str(ent.data.get("location") or "")
    if not loc_id or loc_id == "gone":
        return []
    reached = evidence(campaign, npc_id, mirror=mirror)
    lines: list[str] = []
    loc = campaign.entities.get(loc_id)
    if loc is not None and loc_id in reached:
        desc = str(loc.data.get("description") or "").strip()
        lines.append(f"Place: {loc.name}." + (f" {desc}" if desc else ""))
    people: list[str] = []
    for oid in sorted(reached):
        other = campaign.entities.get(oid)
        if other is None or other.id == npc_id or other.kind not in ("pc", "npc"):
            continue
        if other.kind == "npc" and other.data.get("location") != loc_id:
            continue
        if other.kind == "pc" and campaign.current_location != loc_id:
            continue
        held = []
        for edge in campaign.edges:
            if edge.relation == "holds" and edge.src == other.id and edge.dst in reached:
                item = campaign.entities.get(edge.dst)
                if item is not None:
                    held.append(item.name)
        bit = other.name
        if held:
            bit += " (holding " + ", ".join(held) + ")"
        people.append(bit)
    if people:
        lines.append("People in sight: " + "; ".join(people))
    feats: list[str] = []
    if loc is not None:
        for edge in campaign.edges:
            if edge.src != loc.id or edge.relation != "has_feature":
                continue
            feat = campaign.entities.get(edge.dst)
            if feat is None or feat.id not in reached:
                continue
            local = feat.data.get("local_id") or feat.id
            text = str(feat.data.get("text") or "").strip()
            feats.append(f"{local} ({feat.name})" + (f": {text}" if text else ""))
    if feats:
        lines.append("Places in sight: " + "; ".join(feats))
    found: list[str] = []
    for edge in campaign.edges:
        if edge.relation != "located_at" or edge.dst != loc_id:
            continue
        obj = campaign.entities.get(edge.src)
        if obj is not None and obj.id in reached:
            found.append(f"{obj.id} ({obj.name})")
    if found:
        lines.append("Things in sight: " + "; ".join(found))
    foes = [
        campaign.entities[oid].name
        for oid in sorted(reached)
        if oid in campaign.entities
        and campaign.entities[oid].kind == "enemy"
        and campaign.entities[oid].alive()
    ]
    if foes:
        lines.append("Threat in sight: " + "; ".join(foes))
    changes = _recent_changes_at(campaign, loc_id, limit=recent_n)
    if changes:
        lines.append("Recent changes here:")
        for text in changes:
            lines.append(f"  - {text}")
    return lines


def describe(campaign, knower: str = "pc", mirror=None) -> list[str]:
    """Lines for a prompt: the pack, and a count of what the walk did not reach.

    Unreached nodes contribute no name and no id. When a Mnestic mirror is
    present, evidence and NPC speech ceilings come from Datalog queries.
    Quorum Frame/Ledger/seal + last-N protocol events append when projected (P1).
    Co-located NPCs get a live surroundings pack so they can react to the place.
    """
    reached = evidence(campaign, knower, mirror=mirror)
    lines = ["Evidence (name only what this walk reaches):"]
    loc_id = campaign.current_location
    loc = campaign.entities.get(loc_id) if loc_id else None
    if loc is not None and loc.id in reached:
        desc = str(loc.data.get("description") or "").strip()
        lines.append(f"Place: {loc.name}." + (f" {desc}" if desc else ""))
    feats = []
    hidden = 0
    if loc is not None:
        for edge in campaign.edges:
            if edge.src != loc.id or edge.relation != "has_feature":
                continue
            feat = campaign.entities.get(edge.dst)
            if feat is None:
                continue
            if feat.id in reached:
                feats.append(feat)
            else:
                hidden += 1
    if feats:
        lines.append("Places in sight:")
        for feat in feats:
            text = str(feat.data.get("text") or "").strip()
            local = feat.data.get("local_id") or feat.id
            lines.append(f"  - {local} ({feat.name})" + (f": {text}" if text else ""))
    if hidden:
        lines.append(f"{hidden} places here are still unseen. Do not name them "
                     "or what they hide.")
    found = []
    carried = []
    shut = 0
    for edge in campaign.edges:
        if edge.relation == "located_at" and edge.dst == loc_id:
            obj = campaign.entities.get(edge.src)
            if obj is None:
                continue
            if obj.id in reached:
                found.append(obj)
            else:
                shut += 1
        elif edge.relation == "holds" and edge.src in reached and edge.dst in reached:
            obj = campaign.entities.get(edge.dst)
            if obj is not None and obj.kind == "object":
                carried.append(obj)
    if found:
        lines.append("Things already found:")
        for obj in found:
            lines.append(f"  - {obj.id} ({obj.name})")
    if carried:
        lines.append("Carried where it can be seen:")
        seen = {o.id for o in found}
        for obj in carried:
            if obj.id in seen:
                continue
            seen.add(obj.id)
            holder = next((e.src for e in campaign.edges
                           if e.dst == obj.id and e.relation == "holds"), "")
            who = campaign.entities.get(holder)
            on = f" — on {who.name}" if who is not None and who.id != knower else ""
            lines.append(f"  - {obj.id} ({obj.name}){on}")
    if shut:
        lines.append(f"{shut} things here are still shut or unnoticed. "
                     "Do not name them.")
    learned = [f.text.strip() for f in campaign.facts if f.id in reached and f.text.strip()]
    if learned:
        lines.append("Facts this person has learned:")
        for text in learned:
            lines.append(f"  - {text}")
    if loc_id:
        for other in campaign.entities.values():
            if other.kind != "npc" or other.data.get("location") != loc_id:
                continue
            seen = npc_surroundings_lines(campaign, other.id, mirror=mirror)
            if seen:
                lines.append(
                    f"What {other.name} perceives here "
                    f"(live — updates as the place changes; react in character):"
                )
                for text in seen:
                    if text.startswith("Recent changes here:"):
                        lines.append(f"  {text}")
                    elif text.startswith("  - "):
                        lines.append(f"  {text}")
                    else:
                        lines.append(f"  - {text}")
            pack = npc_ceiling_lines(campaign, other.id, mirror=mirror)
            if pack:
                lines.append(
                    f"What {other.name} knows and may say "
                    f"(HARD CEILING — invent nothing beyond this):"
                )
                for text in pack:
                    lines.append(f"  - {text}")
                # With a ceiling to answer from, an authored line only gets recited.
                continue
            beats = npc_reference_beats(other.data or {})
            if beats:
                lines.append(
                    f"How {other.name} talks (voice sample only — do not reuse its "
                    f"words; answer what the player just said):"
                )
                lines.append(f"  - {beats[0]}")
    # P1: Quorum Frame/Ledger/seal slice + last-N protocol events.
    proto = protocol_pack(campaign, knower, mirror=mirror)
    if proto.get("lines"):
        lines.extend(proto["lines"])
    return lines


def speakers(campaign) -> list[str]:
    """The player, and anyone standing in the same place."""
    loc = campaign.current_location
    ids = []
    for ent in campaign.entities.values():
        if ent.kind == "pc":
            ids.append(ent.id)
        elif ent.kind == "npc" and ent.data.get("location") == loc:
            ids.append(ent.id)
    return ids


def _page_taught(campaign, obj_id: str) -> bool:
    """True once read/examine has imparted this page's clue to someone."""
    fact = next((f for f in campaign.facts if f.id == f"clue-{obj_id}"), None)
    return bool(fact is not None and (fact.known_by or []))


def _page_body(ent) -> str:
    """Authored words on a readable page (not the short found blurb)."""
    data = ent.data or {}
    parts = []
    for key in ("text", "journal"):
        bit = str(data.get(key) or "").strip()
        if bit:
            parts.append(bit)
    return " ".join(parts)


def _corpus(campaign, allowed: set[str]) -> str:
    bits = []
    for ent in campaign.entities.values():
        if ent.id not in allowed:
            continue
        bits.append(ent.name or "")
        data = ent.data or {}
        page = _page_body(ent) if ent.kind == "object" else ""
        taught = _page_taught(campaign, ent.id) if page else True
        for key in ("description", "text", "found", "personality", "motivations"):
            if not data.get(key):
                continue
            # A carried or revealed page is known by name until it is read.
            # Its body waits for read/examine — same gate as _impart_page.
            if key == "text" and page and not taught:
                continue
            bits.append(str(data[key]))
        know = data.get("knowledge") or []
        if isinstance(know, list):
            bits.extend(str(k) for k in know)
        elif know:
            bits.append(str(know))
    for fact in campaign.facts:
        if fact.id in allowed and fact.text:
            bits.append(fact.text)
    return " ".join(bits).lower()


def _phrase(phrase: str) -> "re.Pattern[str] | None":
    parts = [re.escape(p) for p in re.split(r"[\s\-]+", phrase.strip().lower()) if p]
    if not parts:
        return None
    body = r"[\s\-]+".join(parts)
    return re.compile(rf"(?<![A-Za-z0-9]){body}(?![A-Za-z0-9])")


def _forbidden(campaign, allowed: set[str]) -> tuple[list, list]:
    """Full names of objects and unseen places the walk did not reach.

    A place you can walk to is not in this set: saying its name is how that way
    becomes known. A phrase the people here are already allowed to say (the bell,
    the harbour) is not treated as a secret just because some other node uses it.
    Single words are not banned — "iron" is a die as well as a wedge.

    Unread page bodies are also banned, even when the page itself is in hand:
    carrying a letter is not the same as having read it.
    """
    corpus = _corpus(campaign, allowed)
    phrases = []
    for ent in campaign.entities.values():
        if ent.id in allowed or ent.kind not in ("object", "feature"):
            continue
        raws = [ent.name]
        # A hyphenated id is a name ("tide-stairs", "harbour-chart"). A single
        # word id ("bell", "place") is ordinary speech and is not banned.
        ident = str(ent.data.get("local_id") or "") if ent.kind == "feature" else ent.id
        if ident and ("-" in ident or " " in ident):
            raws.append(ident)
        for raw in raws:
            text = str(raw or "")
            pat = _phrase(text)
            if pat is None or pat.search(corpus):
                continue
            phrases.append(text)
    for ent in campaign.entities.values():
        if ent.kind != "object" or ent.id not in allowed:
            continue
        body = _page_body(ent)
        if not body or _page_taught(campaign, ent.id):
            continue
        for match in _SENTENCE.finditer(body):
            sent = match.group(0).strip().rstrip(".!?")
            if len(sent.split()) < 4:
                continue
            pat = _phrase(sent)
            if pat is None or pat.search(corpus):
                continue
            phrases.append(sent)
    return phrases, []


_SENTENCE = re.compile(r"[^.!?\n]+(?:[.!?]+)?", re.MULTILINE)


def _table_listeners(campaign, listeners=None) -> list[str]:
    """Who this narration is for. The public channel is the players, not the NPCs."""
    if listeners is not None:
        return [str(who) for who in listeners]
    return [ent.id for ent in campaign.entities.values() if ent.kind == "pc"]


def ground_text(campaign, text: str, mirror=None, *, listeners=None) -> str:
    """Drop any sentence the intended listeners are not all allowed to hear.

    A public line uses the facts every player listener already has. One
    player's private clue stays on that listener's channel. An NPC's private
    knowledge does not widen the table.
    """
    if not text or not str(text).strip():
        return text or ""
    audience = _table_listeners(campaign, listeners)
    packs = [evidence(campaign, who) for who in audience]
    allowed = set.intersection(*packs) if packs else set()
    _ = mirror
    phrases, _tokens = _forbidden(campaign, allowed)
    grounded = _rust_ground_speech(text, phrases)
    if grounded is not None:
        return grounded
    compiled = [_phrase(phrase) for phrase in phrases]
    compiled = [pat for pat in compiled if pat is not None]
    # Line breaks carry structure: ``Name: "line"`` dialogue sits on its own line,
    # and the dialogue split downstream reads it per line.
    out_lines = []
    for line in str(text).split("\n"):
        kept = []
        for match in _SENTENCE.finditer(line):
            sentence = match.group(0)
            if not sentence.strip():
                continue
            if any(p.search(sentence.lower()) for p in compiled):
                continue
            kept.append(sentence)
        out_lines.append(re.sub(r"[ \t]{2,}", " ", "".join(kept)).strip())
    return re.sub(r"\n{3,}", "\n\n", "\n".join(out_lines)).strip()


def _rust_ground_speech(text: str, phrases: list) -> str | None:
    try:
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "ground_speech", None)
    if not callable(call):
        return None
    report = json.loads(call(json.dumps({"text": str(text), "forbidden": list(phrases)})))
    grounded = report.get("text")
    return str(grounded) if grounded is not None else None


# Authored lines the engine speaks for a resolved outcome (a failed knife grab, a
# granted plea). They are not how the NPC answers an ordinary question.
_OUTCOME_LINE = re.compile(
    r"^(?:stay|plea_|knife_|wait_)|_(?:success|fail|again|hold|resolve|finesse|dc|sfx)$")


def npc_reference_beats(npc_data: dict | None, outcomes: bool = False) -> list[str]:
    """Authored ``lines`` beats for tone/guidance — not forced speech.

    By default only conversational lines (``ask`` and other non-outcome keys),
    reduced to their quoted speech: stage directions such as "He will not meet
    your eye" were being copied into narration beside a reply. ``outcomes=True``
    returns every authored line whole, for the grounding corpus.
    """
    lines = (npc_data or {}).get("lines") or {}
    if not isinstance(lines, dict):
        return []
    beats = []
    for key, value in lines.items():
        if not isinstance(value, str):
            continue
        key = str(key)
        if key.endswith("_dc") or key.endswith("_sfx"):
            continue
        if not outcomes and _OUTCOME_LINE.search(key):
            continue
        text = value.strip()
        if not outcomes:
            spoken = re.findall(r'["“]([^"“”]+)(?:["”]|$)', text)
            if spoken:
                text = " ".join(s.strip() for s in spoken if s.strip())
        if len(text) >= 24:
            beats.append(text)
    return beats


def npc_ceiling_lines(campaign, npc_id: str, mirror=None) -> list[str]:
    """What this NPC may say: Mnestic ``npc_may_say`` or Python fallback pack."""
    if mirror is not None and getattr(mirror, "ok", False):
        try:
            ceiling = mirror.npc_may_say(campaign.id, npc_id)
            if ceiling:
                return list(ceiling)
        except Exception:
            pass
    ent = campaign.entities.get(npc_id)
    if ent is None:
        return []
    pack: list[str] = []
    for text in list((ent.data or {}).get("knowledge") or []):
        t = str(text).strip()
        if t and t not in pack:
            pack.append(t)
    theirs = evidence(campaign, npc_id, mirror=mirror)
    for fact in campaign.facts:
        if fact.id in theirs and fact.text and fact.text.strip() not in pack:
            pack.append(fact.text.strip())
    return pack


def _npc_forbidden_phrases(campaign, npc_id: str, ceiling: list[str],
                           mirror=None) -> list:
    """Distinctive phrases other people know that this NPC may not say."""
    allowed_corpus = " ".join(ceiling).lower()
    ent = campaign.entities.get(npc_id)
    if ent is not None:
        data = ent.data or {}
        for key in ("personality", "motivations", "name"):
            if data.get(key):
                allowed_corpus += " " + str(data.get(key)).lower()
        allowed_corpus += " " + (ent.name or "").lower()
    for beat in npc_reference_beats((ent.data if ent else None) or {}, outcomes=True):
        allowed_corpus += " " + beat.lower()

    phrases = []
    seen: set[str] = set()

    def _add_secret(text: str) -> None:
        raw = str(text or "").strip()
        if len(raw.split()) < 4:
            return
        # Prefer a mid-length distinctive span so paraphrases of secrets still match.
        words = re.findall(r"[A-Za-z0-9']+", raw.lower())
        if len(words) < 4:
            return
        for width in (6, 5, 4):
            if len(words) < width:
                continue
            for i in range(0, len(words) - width + 1):
                span = " ".join(words[i:i + width])
                if span in seen or span in allowed_corpus:
                    continue
                pat = _phrase(span)
                if pat is None:
                    continue
                seen.add(span)
                phrases.append(pat)
                return

    for other in campaign.entities.values():
        if other.kind != "npc" or other.id == npc_id:
            continue
        for line in npc_ceiling_lines(campaign, other.id, mirror=mirror):
            _add_secret(line)
    theirs = evidence(campaign, npc_id, mirror=mirror)
    for fact in campaign.facts:
        if fact.id in theirs or not fact.text:
            continue
        # GM / unreached facts this NPC does not hold.
        if fact.kind in ("gm", "secret") or npc_id not in (fact.known_by or []):
            _add_secret(fact.text)
    return phrases


_PROPER = re.compile(r"\b([A-Z][a-zA-Z0-9'\-]{2,})\b")
_PROPER_OK = {
    "The", "A", "An", "And", "But", "Or", "If", "When", "Then", "You", "Your",
    "He", "She", "They", "His", "Her", "Their", "I", "We", "It", "Its", "This",
    "That", "There", "Here", "What", "Why", "How", "Where", "Who", "Aye", "Yes",
    "No", "Sir", "Captain", "Fog",  # ordinary dock address
}


def _proper_base(word: str) -> str:
    """Strip English clitics so ``You'd`` / ``You'll`` compare as ``You``."""
    base = re.sub(r"'(?:d|ll|re|ve|s|m)$", "", word or "", flags=re.IGNORECASE)
    return base or word


def _npc_invented_proper_nouns(sentence: str, allowed_corpus: str) -> bool:
    """True when the line names a proper noun absent from the ceiling/scene pack."""
    corpus = allowed_corpus.lower()
    for match in _PROPER.finditer(sentence):
        word = match.group(1)
        base = _proper_base(word)
        if word in _PROPER_OK or base in _PROPER_OK:
            continue
        # Sentence-initial common words already filtered; require absence from pack.
        if word.lower() not in corpus and base.lower() not in corpus:
            return True
    return False


def ground_npc_speech(campaign, text: str, npc_id: str, mirror=None) -> str:
    """Graph anti-hallucination for one NPC's spoken line.

    1. Reachability gate (``ground_text``) — unreached objects/pages stay shut.
    2. Drop sentences that leak other NPCs' exclusive knowledge / unknown facts.
    3. Drop sentences that introduce proper nouns outside this NPC's Mnestic ceiling
       and the shared scene pack (new secret lore).
    """
    if not text or not str(text).strip() or not npc_id:
        return text or ""
    base = ground_text(campaign, text, mirror=mirror)
    if not base.strip():
        return ""
    ceiling = npc_ceiling_lines(campaign, npc_id, mirror=mirror)
    forbidden = _npc_forbidden_phrases(campaign, npc_id, ceiling, mirror=mirror)
    # Scene pack words the player can already see — allowed colour.
    scene_allowed: set[str] = set()
    for knower in speakers(campaign):
        scene_allowed |= evidence(campaign, knower, mirror=mirror)
    scene_corpus = _corpus(campaign, scene_allowed)
    allowed_corpus = (" ".join(ceiling) + " " + scene_corpus).lower()
    ent = campaign.entities.get(npc_id)
    if ent is not None:
        allowed_corpus += " " + (ent.name or "").lower()
        for beat in npc_reference_beats(ent.data or {}, outcomes=True):
            allowed_corpus += " " + beat.lower()

    kept = []
    for match in _SENTENCE.finditer(base):
        sentence = match.group(0).strip()
        if not sentence:
            continue
        if any(p.search(sentence.lower()) for p in forbidden):
            continue
        if _npc_invented_proper_nouns(sentence, allowed_corpus):
            continue
        kept.append(sentence)
    return " ".join(kept).strip()
