"""Evidence packs by walking the campaign graph.

The store is the graph: entities, edges, and facts. A pack is the set of nodes
reached from a knower. A tucked object or a hidden place is reached only when an
edge says this person knows it. Narration that names a node the walk did not
reach is dropped, so a truth the graph cannot get to cannot be spoken.
"""
from __future__ import annotations

import re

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


def sync_perception(campaign, knower: str) -> None:
    """Write ``knows`` edges for what this person has already perceived.

    The scene and ``known_by`` are the engine's record of a reveal. The edge is
    what a later walk follows. Writing the same edge twice is a no-op.
    """
    ent = campaign.entities.get(knower)
    if ent is None:
        return
    for fact in campaign.facts:
        if knower in (fact.known_by or []):
            _link(campaign, knower, fact.id, "knows")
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


# Protocol / play / speech projection kinds + edges (replace on each sync).
_QUORUM_NODE_KINDS = (
    "ledger_fact", "warrant", "frame_digest", "quorum_pulse", "event", "utterance",
)
_QUORUM_EDGE_RELS = (
    "cites", "on_frame", "sealed", "ledger_of", "frame_of", "pulse_of",
    "in_pulse", "acted", "targets", "said",
)
# Engine event types projected as rich graph event nodes (P0: Quorum play).
_PLAY_EVENT_TYPES = frozenset({"quorum_move"})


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
    """Materialize Quorum Frame / Ledger / seals / play events / speech stubs.

    SQLite ``__quorum__`` data remains authoritative; this projection lets the
    Mnestic mirror and evidence walks see warrants, cites, seals, and
    ``quorum_move`` event nodes (P0 graph spine — docs/design-graph-memory.md).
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

    digest = None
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


def _sync_utterances(campaign, pulse_id: str | None) -> None:
    """Project speech rows as utterance nodes + ``said`` edges (P0 stub)."""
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


def ground_utterance(campaign, text: str, mirror=None) -> str:
    """P0 speech-grounding hook. Full ``ground_text`` ceilings land in P2.

    Call sites should use this before accepting commit speech into shared
    memory so P2 can swap in reachability filtering without new wiring.
    Today this is a passthrough (optionally still safe to call with mirror).
    """
    _ = (campaign, mirror)  # stable signature for P2
    return text or ""


def evidence(campaign, knower: str, mirror=None) -> set[str]:
    """Nodes reached by walking from ``knower``.

    Standing somewhere reaches that place, its open features, and the people
    standing there (and whatever they are visibly holding). A sealed or
    unnoticed object is reached only along a ``knows`` edge, or because this
    person's own scene already records it. A hidden feature likewise. Another
    person's private facts are not reached from here. This walk does not write.

    When ``mirror`` is a live MnesticMirror, the Datalog evidence query is used.
    """
    if mirror is not None and getattr(mirror, "ok", False):
        try:
            return mirror.evidence(campaign.id, knower)
        except Exception:
            pass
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
    for other in campaign.entities.values():
        if other.id in reached:
            continue
        if other.kind == "npc" and other.data.get("location") == loc:
            reached.add(other.id)
    if ent is not None and ent.kind == "pc":
        scene = (ent.data.get("scenes") or {}).get(loc) or {}
        if scene.get("threat"):
            for other in campaign.entities.values():
                if other.kind != "enemy" or not other.alive():
                    continue
                where = other.data.get("location")
                if where == loc:
                    reached.add(other.id)
    holders = set(reached)
    for edge in campaign.edges:
        if edge.relation == "holds" and edge.src in holders:
            reached.add(edge.dst)
    return reached


def describe(campaign, knower: str = "pc", mirror=None) -> list[str]:
    """Lines for a prompt: the pack, and a count of what the walk did not reach.

    Unreached nodes contribute no name and no id. When a Mnestic mirror is
    present, evidence and NPC speech ceilings come from Datalog queries.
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
            if mirror is not None and getattr(mirror, "ok", False):
                try:
                    ceiling = mirror.npc_may_say(campaign.id, other.id)
                except Exception:
                    ceiling = []
                if ceiling:
                    lines.append(
                        f"What {other.name} knows and may say "
                        f"(HARD CEILING — invent nothing beyond this):"
                    )
                    for text in ceiling:
                        lines.append(f"  - {text}")
                    continue
            theirs = evidence(campaign, other.id, mirror=mirror)
            extra = [f.text.strip() for f in campaign.facts
                     if f.id in theirs and f.id not in reached and f.text.strip()]
            authored = list((other.data or {}).get("knowledge") or [])
            pack = []
            for text in authored:
                t = str(text).strip()
                if t and t not in pack:
                    pack.append(t)
            for text in extra:
                if text and text not in pack:
                    pack.append(text)
            if not pack:
                continue
            lines.append(
                f"What {other.name} knows and may say "
                f"(HARD CEILING — invent nothing beyond this):"
            )
            for text in pack:
                lines.append(f"  - {text}")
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
            pat = _phrase(str(raw or ""))
            if pat is None or pat.search(corpus):
                continue
            phrases.append(pat)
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
            phrases.append(pat)
    return phrases, []


_SENTENCE = re.compile(r"[^.!?\n]+(?:[.!?]+)?", re.MULTILINE)


def ground_text(campaign, text: str, mirror=None) -> str:
    """Drop any sentence that names a node no speaker's walk can reach."""
    if not text or not str(text).strip():
        return text or ""
    allowed: set[str] = set()
    for knower in speakers(campaign):
        allowed |= evidence(campaign, knower, mirror=mirror)
    phrases, _tokens = _forbidden(campaign, allowed)
    kept = []
    for match in _SENTENCE.finditer(str(text)):
        sentence = match.group(0)
        if not sentence.strip():
            continue
        if any(p.search(sentence.lower()) for p in phrases):
            continue
        kept.append(sentence.strip())
    return " ".join(kept).strip()
