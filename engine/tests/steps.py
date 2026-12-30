"""Short ways to write a rulebook's procedures in a test, and the answers worked out by hand."""

import hashlib
import json


def digest_of(doc, cards):
    """The number a sealed pile reads as: the start of a hash over what its cards say."""
    held = {card["id"]: card for card in doc.get("cards") or []}
    rows = [{
        "id": name, "text": held[name].get("text", "").strip(),
        "cites": list(held[name].get("cites") or []), "gap": bool(held[name].get("gap")),
    } for name in cards]
    said = json.dumps(rows, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return int(hashlib.sha256(said.encode("utf-8")).hexdigest()[:12], 16)


def unaffordable_pool(attribute, need, have):
    """What a seat reads when its dice cannot pay for a reaction."""
    return (f"Your dice this round don't cover the {attribute} x{need - have} that needs. "
            "Roll the next round to try again.")


def construct(proc_id: str, label: str, steps: list, *, inputs=None, outputs=None,
              cost=None, available=None, reads=None, actor="self") -> dict:
    proc = {
        "id": proc_id, "label": label, "actor": actor, "steps": steps,
        "inputs": inputs or [], "outputs": outputs or [],
    }
    if cost:
        proc["cost"] = cost
    if available:
        proc["available"] = available
    if reads:
        proc["reads"] = reads
    return proc


def document(procedures: list, *, revision="1", resources=None, tracks=None,
             zones=None, dice=None, pools=None, pool=None, blows=None, cards=None, tokens=None,
             conditions=None, time=None, ends=None, events=None, sheet=None,
             presents=None, facts=None, values=None, instruments=None) -> dict:
    doc = {"version": 1, "revision": revision, "procedures": procedures}
    for key, value in (
        ("resources", resources), ("tracks", tracks), ("zones", zones),
        ("dice", dice), ("pools", pools), ("pool", pool), ("blows", blows),
        ("cards", cards), ("tokens", tokens), ("conditions", conditions),
        ("time", time), ("ends", ends), ("events", events), ("sheet", sheet),
        ("presents", presents), ("facts", facts), ("values", values),
        ("instruments", instruments),
    ):
        if value is not None:
            doc[key] = value
    return doc
