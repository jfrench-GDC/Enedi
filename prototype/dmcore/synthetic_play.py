"""Synthetic / automated playtest runner for Stats.

Drives an Engine with a heuristic-first player policy and optional LLM fallback.
Writes campaigns into studio.sqlite with full action_log / events for the Stats
dashboard. Works with zero prior human plays.
"""
from __future__ import annotations

import random
import time
from typing import Any, Callable

from .dice import Roller
from .engine import Engine, EngineError
from .scenario import Scenario
from .session import execute_action
from .state import StateStore, new_id


DEFAULT_STEP_CAP = 80
DEFAULT_BATCH_WALL_S = 120.0


def _pc(engine: Engine):
    return next((e for e in engine.campaign.entities.values() if e.kind == "pc"), None)


def _here(engine: Engine):
    loc = engine.campaign.current_location
    return engine.campaign.entities.get(loc) if loc else None


def _scene(engine: Engine) -> dict:
    pc = _pc(engine)
    here = engine.campaign.current_location or ""
    if pc is None or not here:
        return {}
    scenes = pc.data.get("scenes") if isinstance(pc.data.get("scenes"), dict) else {}
    return dict(scenes.get(here) or {})


def heuristic_choose(
    engine: Engine, *, manifest: dict | None = None, skip: set[str] | None = None,
) -> dict | None:
    """Pick the next action from state. Returns None when the heuristic abstains.

    ``skip`` holds fingerprint keys of actions that already failed this run so the
    policy does not hammer the same illegal take/move forever.
    """
    panels = set((manifest or {}).get("panels") or [])
    banned = skip or set()
    pc = _pc(engine)
    if pc is None:
        return None

    def _emit(spec: dict) -> dict | None:
        key = _spec_key(spec)
        if key in banned:
            return None
        return spec

    # Defence reaction while a blow is pending.
    pending = pc.data.get("pending_attack")
    if pending and ("reactions" in panels or engine.campaign.ruleset == "dicebound"):
        # D-038: once the round's counter is spent (or failed) only taking the blow is left.
        reaction_open = True
        if hasattr(engine, "reaction_state") and engine.reaction_limit() is not None:
            reaction_open = bool(engine.reaction_state(pc.id).get("allowed"))
        reactions = list(pc.data.get("reactions") or [])
        if not reactions:
            reactions = ["block", "dodge", "cover"]
        for rid in (reactions if reaction_open else []):
            name = rid if isinstance(rid, str) else str((rid or {}).get("id") or "")
            if name:
                picked = _emit({"type": "react", "actor": pc.id, "reaction": name})
                if picked:
                    return picked
        picked = _emit({"type": "resolve", "actor": pc.id})
        if picked:
            return picked

    here = _here(engine)
    scene = _scene(engine)
    visited = set(str(p) for p in (pc.data.get("known_places") or []) if str(p).strip())

    # Glance / look first when the scene is still empty — reveals takeables.
    if not (scene.get("features") or scene.get("objects")):
        for attempt in (
            {"type": "glance", "actor": pc.id},
            {"type": "look", "actor": pc.id},
        ):
            picked = _emit(attempt)
            if picked:
                return picked

    # Examine unseen features already noticed.
    examined = {str(i) for i in (scene.get("examined") or [])}
    for fid in scene.get("features") or []:
        fid = str(fid)
        if fid and fid not in examined:
            picked = _emit({"type": "examine", "actor": pc.id, "feature": fid})
            if picked:
                return picked

    # Take obvious takeables in the open (skip inventory / hands / banned).
    held = set(str(i) for i in (pc.data.get("inventory") or []) if str(i).strip())
    held.update(str(i) for i in (pc.data.get("hands") or []) if str(i).strip())
    for card in (pc.inventory or []):
        if isinstance(card, dict) and card.get("id"):
            held.add(str(card["id"]))
    for obj in engine.campaign.entities.values():
        if obj.kind != "object":
            continue
        if obj.id in held:
            continue
        at = str(obj.data.get("at") or obj.data.get("location") or "")
        if at and at not in ("", engine.campaign.current_location):
            continue
        # Skip items still on an NPC belt / feature the player has not cleared.
        if obj.data.get("carrier") or obj.data.get("held_by"):
            continue
        feat = str(obj.data.get("feature") or "")
        features_seen = {str(i) for i in (scene.get("features") or [])}
        if feat and feat not in features_seen:
            continue
        picked = _emit({"type": "take", "actor": pc.id, "item": obj.id})
        if picked:
            return picked

    # Prefer unlocked unexplored exits.
    if here is not None:
        if engine._foes_block_exit(pc):
            return None
        exits = list(here.data.get("exits") or [])
        ranked = []
        for dest_id in exits:
            dest = engine.campaign.entities.get(dest_id)
            if dest is None:
                continue
            blocked = engine._exit_lock_blocks(here, dest_id, pc)
            if blocked:
                continue
            unexplored = dest_id not in visited
            ranked.append((0 if unexplored else 1, dest_id))
        ranked.sort()
        for _, dest_id in ranked:
            picked = _emit({"type": "move", "actor": pc.id, "location": dest_id})
            if picked:
                return picked

    return None


def _spec_key(spec: dict) -> str:
    t = str(spec.get("type") or "")
    if t == "move":
        return f"move:{spec.get('location')}"
    if t == "take":
        return f"take:{spec.get('item')}"
    if t == "examine":
        return f"examine:{spec.get('feature')}"
    if t == "react":
        return f"react:{spec.get('reaction')}"
    return t


def llm_choose(engine: Engine, provider=None) -> dict | None:
    """Ask a provider for a single action JSON. Returns None if unavailable."""
    if provider is None:
        return None
    try:
        # Minimal cue: location + open exits. Providers differ; keep best-effort.
        here = _here(engine)
        exits = list((here.data.get("exits") if here is not None else None) or [])
        prompt = (
            "Choose one legal player action as JSON with a type field "
            f"(move/examine/take/look/glance/react/resolve). "
            f"You are at {(here.name if here else '?')}; exits={exits}."
        )
        reply = provider.complete(prompt) if hasattr(provider, "complete") else None
        if isinstance(reply, dict) and reply.get("type"):
            return reply
        text = getattr(reply, "text", None) or (reply if isinstance(reply, str) else "")
        if not text:
            return None
        import json
        import re
        m = re.search(r"\{[^{}]+\}", text)
        if not m:
            return None
        data = json.loads(m.group(0))
        if isinstance(data, dict) and data.get("type"):
            return data
    except Exception:
        return None
    return None


def run_synthetic(
    scenario: Scenario,
    store: StateStore,
    *,
    seed: int | None = None,
    deterministic: bool = True,
    play_source: str = "scripted",
    step_cap: int = DEFAULT_STEP_CAP,
    manifest: dict | None = None,
    provider=None,
    use_llm: bool = True,
    campaign_id: str | None = None,
    pin_source: str = "play",
) -> dict[str, Any]:
    """Run one synthetic playthrough; return a summary dict."""
    document = dict(scenario.raw or {})
    revision = store.upsert_scenario_version(
        scenario.id, document, source=pin_source,
    )
    cid = campaign_id or new_id("camp")
    if deterministic and seed is None:
        seed = random.randint(1, 2**31 - 1)
    if not deterministic:
        seed = None
    campaign = scenario.build_campaign(cid, seed=seed if deterministic else None)
    campaign.play_source = play_source
    campaign.scenario_revision = revision
    campaign.seed = seed
    campaign.deterministic = bool(deterministic)
    store.create_campaign(campaign)
    roller = Roller(seed=seed) if deterministic else Roller()
    engine = Engine(campaign, store=store, roller=roller)
    steps = 0
    chooser_counts = {"heuristic": 0, "llm": 0}
    skip: set[str] = set()
    stop_reason = "step_cap"
    while steps < step_cap:
        steps += 1
        if campaign.status in ("won", "lost"):
            stop_reason = campaign.status
            break
        pc = _pc(engine)
        if pc is not None and not pc.alive():
            campaign.status = "lost"
            store.save(campaign)
            stop_reason = "dead"
            break

        spec = heuristic_choose(engine, manifest=manifest, skip=skip)
        chooser = "heuristic"
        if spec is None and use_llm:
            spec = llm_choose(engine, provider=provider)
            chooser = "llm"
        if spec is None:
            stop_reason = "needs_choice"
            engine.record_event("blocked", {
                "kind": "needs_choice",
                "place": campaign.current_location,
                "reason": "heuristic and LLM abstained",
                "actor": pc.id if pc else "pc",
            })
            break

        try:
            execute_action(spec, engine, chooser=chooser)
            chooser_counts[chooser] = chooser_counts.get(chooser, 0) + 1
        except EngineError:
            chooser_counts[chooser] = chooser_counts.get(chooser, 0) + 1
            skip.add(_spec_key(spec))
            continue

    store.save(engine.campaign)
    return {
        "campaign_id": campaign.id,
        "status": campaign.status,
        "location": campaign.current_location,
        "steps": steps,
        "stop_reason": stop_reason,
        "seed": seed,
        "deterministic": deterministic,
        "scenario_revision": revision,
        "play_source": play_source,
        "chooser": chooser_counts,
        "replayable": bool(deterministic and seed is not None),
    }


def run_automated_playtests(
    scenario: Scenario,
    store: StateStore,
    *,
    n_det: int = 5,
    n_live: int = 5,
    step_cap: int = DEFAULT_STEP_CAP,
    wall_s: float = DEFAULT_BATCH_WALL_S,
    manifest: dict | None = None,
    provider=None,
    use_llm: bool = True,
) -> dict[str, Any]:
    """Batch synthetic runs (default 5 seeded + 5 live). Safe on empty DBs."""
    started = time.monotonic()
    runs: list[dict] = []
    notes: list[str] = []
    if not use_llm or provider is None:
        notes.append("heuristic_only")

    for i in range(max(0, int(n_det))):
        if time.monotonic() - started > wall_s:
            notes.append("wall_clock_budget")
            break
        runs.append(run_synthetic(
            scenario, store, seed=10_000 + i, deterministic=True,
            step_cap=step_cap, manifest=manifest, provider=provider,
            use_llm=use_llm,
        ))
    for i in range(max(0, int(n_live))):
        if time.monotonic() - started > wall_s:
            notes.append("wall_clock_budget")
            break
        runs.append(run_synthetic(
            scenario, store, deterministic=False,
            step_cap=step_cap, manifest=manifest, provider=provider,
            use_llm=use_llm,
        ))
    return {
        "ok": True,
        "scenario_id": scenario.id,
        "runs": runs,
        "count": len(runs),
        "notes": notes,
        "elapsed_s": round(time.monotonic() - started, 3),
    }
