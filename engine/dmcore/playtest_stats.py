"""Playtest Stats: feature manifest, aggregate dashboard, per-run dossier, replay.

The Studio worker exchanges one JSON argument array and one response object per
line. It retains a connection, not a result cache: each request reads a fresh
SQLite snapshot so batch and live writes appear without restarting the worker.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sqlite3
import sys
import time
from collections import Counter, defaultdict
from copy import deepcopy
from collections.abc import Callable, Iterator
from contextlib import contextmanager, redirect_stdout
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Any

from .dice import Roller
from . import paths
from .engine import Engine, EngineError
from .scenario import Scenario, load_scenario
from .session import execute_action
from .state import StateStore, new_id
from .systems import profile_for
from .synthetic_play import run_automated_playtests, run_synthetic


# --------------------------------------------------------------------------- #
# Feature manifest
# --------------------------------------------------------------------------- #
def feature_manifest(
    scenario_doc: dict | None = None,
    ruleset_id: str | None = None,
    *,
    observed_event_types: set[str] | None = None,
) -> dict[str, Any]:
    """Derive which Stats panels apply from profile + scenario + observed events."""
    doc = scenario_doc if isinstance(scenario_doc, dict) else {}
    ruleset = str(ruleset_id or doc.get("ruleset") or "").strip().lower()
    try:
        profile = profile_for(ruleset) if ruleset else {}
    except Exception:
        profile = {}
    sheet = str(profile.get("sheet") or "").strip().lower()
    family = str(profile.get("family") or ruleset or "").strip().lower()
    labels = dict(profile.get("labels") or {})
    panels = {"kpi", "outcomes_by_source", "stuck", "versions", "checks"}

    places = doc.get("locations") or []
    if places:
        panels.add("routes")

    has_discoveries = False
    has_climate = False
    has_clocks = False
    has_encounters = bool(doc.get("encounters"))
    has_objectives = bool(doc.get("objectives"))
    has_aspects = False
    has_sanity = bool(profile.get("sanity"))
    has_journal = bool(doc.get("journal") or doc.get("journal_file"))

    for loc in places if isinstance(places, list) else []:
        if not isinstance(loc, dict):
            continue
        if loc.get("features") or loc.get("items"):
            has_discoveries = True
        env = loc.get("environment")
        if env:
            has_climate = True
        if loc.get("clock") or loc.get("clocks"):
            has_clocks = True
        for feat in loc.get("features") or []:
            if isinstance(feat, dict) and (feat.get("clock") or feat.get("clocks")):
                has_clocks = True

    for item in doc.get("items") or []:
        if isinstance(item, dict):
            has_discoveries = True
            if item.get("light"):
                has_climate = True

    for enemy in doc.get("enemies") or []:
        if isinstance(enemy, dict) and (
            enemy.get("hp") is not None or enemy.get("attack_table") or enemy.get("to_hit")
        ):
            has_encounters = True
        if isinstance(enemy, dict) and enemy.get("clocks"):
            has_clocks = True

    for member in doc.get("party") or []:
        if not isinstance(member, dict):
            continue
        if member.get("dice"):
            panels.add("pool_faces")
        if member.get("aspects") or member.get("stunts") or member.get("fate_points") is not None:
            has_aspects = True
        if member.get("attention") is not None or member.get("refresh_attention") is not None:
            panels.add("quorum")
        if member.get("sanity") is not None or member.get("max_sanity") is not None:
            has_sanity = True

    if has_discoveries or has_journal or doc.get("facts"):
        panels.add("discoveries")
    if has_objectives:
        panels.add("objectives")
    if has_encounters:
        panels.add("combat")
    if has_climate:
        panels.add("climate")
    if has_clocks:
        panels.add("clocks")
    if has_sanity:
        panels.add("sanity")
    if profile.get("pool") or sheet == "dice":
        panels.add("pool_faces")
    if profile.get("hands"):
        panels.add("hands_resource")
    if sheet == "fudge" or has_aspects:
        panels.add("aspects")
    if profile.get("quorum") or sheet == "quorum":
        panels.add("quorum")
    if profile.get("reactions"):
        panels.add("reactions")

    observed = observed_event_types or set()
    if observed & {"attack_pending", "strike", "enemy_attack", "damage", "victory", "rout"}:
        panels.add("combat")
    if observed & {"climate", "lit_heal", "remain"}:
        panels.add("climate")
    if observed & {"sanity", "omen", "cure"}:
        panels.add("sanity")
    if "quorum_move" in observed:
        panels.add("quorum")
    if observed & {"reaction"}:
        panels.add("reactions")

    clusters = {
        "moves": ["move", "arrive", "force_exit", "depart"],
        "discoveries": ["glance", "look", "examine", "study", "recall", "read", "take",
                        "fact", "fact_learned", "journal"],
        "checks": ["ability_used", "roll_round"],
        "combat": ["attack_pending", "reaction", "enemy_attack", "strike", "damage",
                   "heal", "rout", "victory", "status"],
        "climate": ["climate", "remain", "lit_heal", "break_item"],
        "mind": ["sanity", "omen", "cure", "death"],
        "protocol": ["quorum_move"],
        "blocked": ["blocked"],
    }
    present_clusters = [
        name for name, types in clusters.items()
        if not observed or (observed & set(types)) or name in ("moves", "checks", "blocked")
    ]

    return {
        "panels": sorted(panels),
        "labels": labels,
        "sheet": sheet,
        "family": family,
        "ruleset": ruleset,
        "event_clusters": {k: clusters[k] for k in present_clusters if k in clusters},
        "roll_format": sheet or "generic",
    }


# --------------------------------------------------------------------------- #
# Listing / filtering
# --------------------------------------------------------------------------- #
@dataclass(frozen=True)
class _RunFilter:
    scenario_id: str
    source: str | None = None
    revision: str | None = None
    deterministic: bool | None = None
    campaign_id: str | None = None

    def where(self) -> tuple[str, tuple]:
        terms = ["c.scenario_id = ?"]
        params: list[Any] = [self.scenario_id]
        if self.source and self.source != "all":
            terms.append("COALESCE(NULLIF(c.play_source, ''), 'unknown') = ?")
            params.append(self.source)
        if self.revision:
            terms.append("c.scenario_revision = ?")
            params.append(self.revision)
        if self.deterministic is not None:
            terms.append("(c.deterministic <> 0) = ?")
            params.append(self.deterministic)
        if self.campaign_id:
            terms.append("c.id = ?")
            params.append(self.campaign_id)
        return " AND ".join(terms), tuple(params)


def _outcome(status: str | None, *, victory: bool, death: bool) -> str:
    if status in ("won", "lost"):
        return status
    if victory:
        return "won"
    if death:
        return "lost"
    return "incomplete" if not status or status == "active" else status


def _native_store(store: StateStore):
    native = getattr(store, "_native", None)
    if native is not None and callable(getattr(native, "stats_run_summaries", None)):
        return native
    return None


def _filter_payload(scope: _RunFilter) -> str:
    return json.dumps({
        "scenario_id": scope.scenario_id,
        "source": scope.source,
        "revision": scope.revision,
        "deterministic": scope.deterministic,
        "campaign_id": scope.campaign_id,
    })


def _run_summaries(
    store: StateStore, scope: _RunFilter, *, grid: bool, aggregates: bool = False,
) -> list:
    native = _native_store(store)
    if native is not None:
        return json.loads(native.stats_run_summaries(_filter_payload(scope), grid, aggregates))
    # Keep one result row per campaign regardless of log size. Match on the
    # scenario/cohort in SQL instead of constructing a list of campaign IDs.
    where, params = scope.where()
    grid_ctes = """
        , actions AS (
            SELECT a.campaign_id, COUNT(*) AS count
            FROM cohort c JOIN action_log a ON a.campaign_id = c.id GROUP BY a.campaign_id
        ), rolls AS (
            SELECT r.campaign_id, COUNT(*) AS count
            FROM cohort c JOIN roll_log r ON r.campaign_id = c.id GROUP BY r.campaign_id
        )
    """ if grid else ""
    grid_columns = """
        , c.created_at, c.seed, COALESCE(a.count, 0) AS action_count,
          COALESCE(r.count, 0) AS roll_count
    """ if grid else ""
    grid_joins = """
        LEFT JOIN actions a ON a.campaign_id = c.id
        LEFT JOIN rolls r ON r.campaign_id = c.id
    """ if grid else ""
    return store.conn.execute(
        f"""WITH cohort AS (
                SELECT c.rowid AS campaign_order, c.* FROM campaigns c WHERE {where}
            ), events AS (
                SELECT e.campaign_id, COUNT(*) AS count, MAX(e.type = 'victory') AS victory,
                       MAX(e.type = 'death') AS death
                FROM cohort c JOIN event_log e ON e.campaign_id = c.id GROUP BY e.campaign_id
            ) {grid_ctes}
            SELECT c.id, c.status, c.play_source, c.scenario_revision, c.deterministic,
                   c.current_location, c.updated_at, COALESCE(e.count, 0) AS event_count,
                   e.victory, e.death {', c.objectives, c.ruleset' if aggregates else ''}
                   {grid_columns}
            FROM cohort c LEFT JOIN events e ON e.campaign_id = c.id {grid_joins}
            ORDER BY c.updated_at DESC, c.campaign_order""",
        params,
    ).fetchall()


def _pinned_documents(
    store: StateStore, scope: _RunFilter, *, first_only: bool = False,
) -> dict[str, dict]:
    native = _native_store(store)
    if native is not None:
        return json.loads(native.stats_pinned_documents(_filter_payload(scope), first_only))
    where, params = scope.where()
    if first_only:
        query = f"""SELECT v.revision, v.document
                    FROM campaigns c JOIN scenario_versions v ON v.revision = c.scenario_revision
                    WHERE {where} ORDER BY c.updated_at DESC, c.rowid LIMIT 1"""
    else:
        query = f"""SELECT v.revision, v.document FROM (
                        SELECT DISTINCT c.scenario_revision FROM campaigns c WHERE {where}
                    ) refs JOIN scenario_versions v ON v.revision = refs.scenario_revision"""
    return {r["revision"]: json.loads(r["document"]) for r in store.conn.execute(query, params)}


def _location_names(doc: dict) -> dict[str, str]:
    return {
        loc["id"]: loc.get("name") or loc["id"]
        for loc in doc.get("locations") or []
        if isinstance(loc, dict) and loc.get("id")
    }


def _grid_rows(scenario_id: str, rows: list[sqlite3.Row], pins: dict[str, dict]) -> list[dict]:
    names = {rev: _location_names(doc) for rev, doc in pins.items()}
    return [
        {
            "id": row["id"],
            "scenario_id": scenario_id,
            "status": row["status"],
            "outcome": _outcome(row["status"], victory=row["victory"], death=row["death"]),
            "play_source": row["play_source"] or "unknown",
            "scenario_revision": row["scenario_revision"],
            "revision_short": (row["scenario_revision"] or "")[:8],
            "seed": row["seed"],
            "deterministic": bool(row["deterministic"]),
            "replayable": bool(row["deterministic"] and row["seed"] is not None
                               and row["scenario_revision"] in pins and row["action_count"]),
            "created_at": row["created_at"],
            "updated_at": row["updated_at"],
            "last_location": row["current_location"],
            "last_location_name": names.get(row["scenario_revision"], {}).get(
                row["current_location"], row["current_location"],
            ),
            "event_count": row["event_count"],
            "action_count": row["action_count"],
            "roll_count": row["roll_count"],
        }
        for row in rows
    ]


def list_playthroughs(
    store: StateStore, scenario_id: str, *, source: str | None = None,
    revision: str | None = None, deterministic: bool | None = None,
) -> list[dict]:
    scope = _RunFilter(scenario_id, source, revision, deterministic)
    rows = _run_summaries(store, scope, grid=True)
    return _grid_rows(scenario_id, rows, _pinned_documents(store, scope) if rows else {})


# --------------------------------------------------------------------------- #
# Aggregate dashboard
# --------------------------------------------------------------------------- #
def _versions(store: StateStore, scope: _RunFilter, live_revision: str | None) -> list[dict]:
    # Compare versions across the same source/dice cohort, not just the active
    # revision or focused row. Event-backed wins need only an indexed existence check.
    native = _native_store(store)
    if native is not None:
        rows = json.loads(native.stats_versions(_filter_payload(scope)))
    else:
        where, params = replace(scope, revision=None, campaign_id=None).where()
        rows = store.conn.execute(
            f"""WITH plays AS (
                    SELECT c.scenario_revision, COUNT(*) AS play_count,
                           SUM(CASE c.status WHEN 'won' THEN 1 WHEN 'lost' THEN 0
                               ELSE EXISTS (
                                   SELECT 1 FROM event_log e
                                   WHERE e.campaign_id = c.id AND e.type = 'victory'
                               ) END) AS wins
                    FROM campaigns c WHERE {where} AND c.scenario_revision IS NOT NULL
                    GROUP BY c.scenario_revision
                )
                SELECT v.revision, v.scenario_id, v.captured_at, v.source,
                       COALESCE(p.play_count, 0) AS play_count, p.wins
                FROM scenario_versions v LEFT JOIN plays p ON p.scenario_revision = v.revision
                WHERE v.scenario_id = ? ORDER BY v.captured_at DESC, v.rowid""",
            (*params, scope.scenario_id),
        )
    versions = []
    for row in rows:
        version = dict(row)
        wins = version.pop("wins") or 0
        n = version["play_count"]
        versions.append({
            **version,
            "revision_short": row["revision"][:8],
            "win_rate": round(100.0 * wins / n, 1) if n else 0.0,
            "is_live": bool(live_revision and row["revision"] == live_revision),
        })
    return versions


def _panel_events(
    store: StateStore, scope: _RunFilter, types: list[str], *, ordered: bool = False,
) -> list:
    native = _native_store(store)
    if native is not None:
        return json.loads(
            native.stats_panel_events(_filter_payload(scope), json.dumps(types), ordered)
        )
    where, params = scope.where()
    marks = ", ".join("?" for _ in types)
    # Only stuck-row tie-breaking depends on first-seen campaign/event order.
    order = "ORDER BY c.updated_at DESC, c.rowid, e.rowid" if ordered else ""
    return store.conn.execute(
        f"""SELECT e.campaign_id, e.type, e.payload
            FROM campaigns c JOIN event_log e ON e.campaign_id = c.id
            WHERE {where} AND e.type IN ({marks}) {order}""",
        (*params, *types),
    ).fetchall()


def _pct(num: int, n: int) -> float:
    return round(100.0 * num / n, 1) if n else 0.0


def _routes(doc: dict, n: int, reached: dict) -> list[dict]:
    out = []
    for pid, name in _location_names(doc).items():
        count = n if pid == doc.get("starting_location") else len(reached.get(pid, ()))
        out.append({"id": pid, "name": name, "reached": count, "total": n, "rate": _pct(count, n)})
    return out


_COMPLETE = ("complete", "won", "done")


def scenario_dashboard(
    store: StateStore,
    scenario_id: str,
    scenario_doc: dict | None = None,
    *,
    source: str | None = None,
    revision: str | None = None,
    deterministic: bool | None = None,
    campaign_id: str | None = None,
    live_revision: str | None = None,
    omit_playthroughs: bool = False,
) -> dict[str, Any]:
    cohort = _RunFilter(scenario_id, source, revision, deterministic)
    scope = replace(cohort, campaign_id=campaign_id) if campaign_id else cohort
    pins: dict[str, dict] = {}
    if omit_playthroughs:
        rows = _run_summaries(store, scope, grid=False, aggregates=True)
        if campaign_id and not rows:
            scope = cohort
            rows = _run_summaries(store, scope, grid=False, aggregates=True)
        cohort_rows = rows  # Valid focus implies a nonempty filtered cohort.
        if scenario_doc is None and rows:
            pins = _pinned_documents(store, scope, first_only=True)
    else:
        cohort_rows = _run_summaries(store, cohort, grid=True, aggregates=True)
        rows = [r for r in cohort_rows if r["id"] == campaign_id] if campaign_id else cohort_rows
        if campaign_id and not rows:
            scope = cohort
            rows = cohort_rows
        if cohort_rows:
            pins = _pinned_documents(store, cohort)
    doc = scenario_doc if scenario_doc is not None else next(
        (pins[r["scenario_revision"]] for r in rows if r["scenario_revision"] in pins), {},
    )
    where, params = scope.where()
    native = _native_store(store)
    if rows and native is not None:
        observed = set(json.loads(native.stats_event_types(_filter_payload(scope))))
    elif rows:
        observed = {
            r["type"] for r in store.conn.execute(
                f"""SELECT DISTINCT e.type FROM campaigns c JOIN event_log e ON e.campaign_id = c.id
                    WHERE {where}""",
                params,
            )
        }
    else:
        observed = set()
    ruleset = str(doc.get("ruleset") or (rows[0]["ruleset"] if rows else "") or "")
    manifest = feature_manifest(doc, ruleset, observed_event_types=observed)
    panels = set(manifest["panels"])
    n = len(rows)
    outcomes = Counter(_outcome(r["status"], victory=r["victory"], death=r["death"]) for r in rows)
    by_source = Counter(r["play_source"] or "unknown" for r in rows)
    event_counts_sorted = sorted(r["event_count"] for r in rows)

    def _percentile(vals: list[int], p: float) -> float:
        if not vals:
            return 0.0
        if len(vals) == 1:
            return float(vals[0])
        k = (len(vals) - 1) * p
        f = int(k)
        c = min(f + 1, len(vals) - 1)
        return round(vals[f] + (vals[c] - vals[f]) * (k - f), 1)

    kpi = {
        "runs": n,
        "win_rate": _pct(outcomes["won"], n),
        "loss_rate": _pct(outcomes["lost"], n),
        "incomplete_rate": _pct(outcomes["incomplete"] + outcomes["active"], n),
        "median_events": _percentile(event_counts_sorted, 0.5),
        "p90_events": _percentile(event_counts_sorted, 0.9),
        "deterministic_pct": _pct(sum(bool(r["deterministic"]) for r in rows), n),
    }

    # Read only payloads used by dashboard panels. One pass over these events
    # builds unique-run sets, instead of re-scanning logs per route/feature.
    reached: dict[str, set] = defaultdict(set)
    discovery_reached: dict[str, set] = defaultdict(set)
    examined: dict[str, set] = defaultdict(set)
    completed: dict[str, set] = defaultdict(set)
    stuck_attempts: Counter = Counter()
    stuck_runs: dict[tuple, set] = defaultdict(set)
    for row in rows:
        if "routes" in panels:
            reached[row["current_location"]].add(row["id"])
        if "discoveries" in panels:
            discovery_reached[row["current_location"]].add(row["id"])
    types = {"blocked"}
    if panels & {"routes", "discoveries"}:
        types.update(("move", "arrive"))
    if "discoveries" in panels:
        types.add("examine")
    if "objectives" in panels:
        types.add("objective")
    types &= observed
    if types:
        for event in _panel_events(store, scope, sorted(types), ordered="blocked" in types):
            cid, kind = event["campaign_id"], event["type"]
            payload = json.loads(event["payload"] or "{}")
            if not isinstance(payload, dict):
                continue
            if kind in ("move", "arrive"):
                to, location = payload.get("to"), payload.get("location")
                if isinstance(to, str):
                    reached[to].add(cid)
                    discovery_reached[to].add(cid)
                if isinstance(location, str):
                    reached[location].add(cid)
            elif kind == "blocked":
                key = (str(payload.get("kind") or "blocked"), str(payload.get("reason") or "")[:80])
                stuck_attempts[key] += 1
                stuck_runs[key].add(cid)
            elif kind == "examine" and isinstance(payload.get("feature"), str):
                examined[payload["feature"]].add(cid)
            elif (kind == "objective" and isinstance(payload.get("name"), str)
                  and payload.get("status") in _COMPLETE):
                completed[payload["name"]].add(cid)
    stuck = [
        {"kind": kind, "reason": reason, "count": count, "rate": _pct(len(stuck_runs[kind, reason]), n)}
        for (kind, reason), count in stuck_attempts.most_common(12)
    ]

    discoveries = []
    if "discoveries" in panels:
        start = doc.get("starting_location")
        for loc in doc.get("locations") or []:
            if not isinstance(loc, dict):
                continue
            place = loc.get("id")
            reached_place = discovery_reached[place]
            denom = n if place == start else len(reached_place)
            for feat in loc.get("features") or []:
                if not isinstance(feat, dict) or not feat.get("id"):
                    continue
                fid = feat["id"]
                found = len(examined[fid] if place == start else examined[fid] & reached_place)
                discoveries.append({
                    "id": fid, "name": feat.get("name") or fid, "place": place,
                    "found": found, "denom": denom, "rate": _pct(found, denom),
                })

    # Chooser mix
    if rows and native is not None:
        chooser = {
            row["chooser"]: row["count"]
            for row in json.loads(native.stats_choosers(_filter_payload(scope)))
        }
    elif rows:
        chooser = {
            row["chooser"]: row["count"]
            for row in store.conn.execute(
                f"""SELECT a.chooser, COUNT(*) AS count
                    FROM campaigns c JOIN action_log a ON a.campaign_id = c.id
                    WHERE {where} AND a.chooser <> '' GROUP BY a.chooser""",
                params,
            )
        }
    else:
        chooser = {}
    if chooser:
        manifest["panels"] = sorted(panels | {"chooser"})

    # Objectives
    objectives = []
    if "objectives" in panels:
        for row in rows:
            for name, state in json.loads(row["objectives"] or "{}").items():
                if isinstance(state, dict) and state.get("status") in _COMPLETE:
                    completed[name].add(row["id"])
        for obj in doc.get("objectives") or []:
            if not isinstance(obj, dict):
                continue
            name = obj.get("name") or obj.get("id") or ""
            if not name:
                continue
            done = len(completed[name])
            objectives.append({"name": name, "complete": done, "total": n, "rate": _pct(done, n)})

    if rows and native is not None:
        check_pass, check_fail = native.stats_check_counts(_filter_payload(scope))
    elif rows:
        check_pass, check_fail = store.conn.execute(
            f"""SELECT COUNT(CASE WHEN LOWER(r.outcome) IN
                                 ('success', 'hit', 'pass', 'regular', 'hard', 'extreme') THEN 1 END),
                       COUNT(CASE WHEN LOWER(r.outcome) IN ('fail', 'failure', 'miss') THEN 1 END)
                FROM campaigns c JOIN roll_log r ON r.campaign_id = c.id WHERE {where}""",
            params,
        ).fetchone()
    else:
        check_pass, check_fail = (0, 0)
    checks = {
        "pass": check_pass,
        "fail": check_fail,
        "pass_rate": _pct(check_pass, check_pass + check_fail),
    }

    payload = {
        "scenario_id": scenario_id,
        "manifest": manifest,
        "filter": {
            "source": source or "all",
            "revision": revision,
            "deterministic": deterministic,
            "campaign": scope.campaign_id,
        },
        "kpi": kpi,
        "outcomes": dict(outcomes),
        "outcomes_by_source": dict(by_source),
        "routes": _routes(doc, n, reached) if "routes" in panels else [],
        "stuck": stuck,
        "versions": _versions(store, cohort, live_revision),
        "discoveries": discoveries,
        "objectives": objectives,
        "checks": checks,
        "chooser": chooser,
        "empty": not cohort_rows,
        "focused": bool(scope.campaign_id),
    }
    if not omit_playthroughs:
        payload["playthroughs"] = _grid_rows(scenario_id, cohort_rows, pins)
    return payload


# --------------------------------------------------------------------------- #
# Per-run dossier
# --------------------------------------------------------------------------- #
def playthrough_dossier(
    store: StateStore, campaign_id: str, *, cohort: dict | None = None,
    scenario_id: str | None = None,
) -> dict[str, Any]:
    c = store.load_campaign_metadata(campaign_id)
    if scenario_id is not None and c.scenario_id != scenario_id:
        raise ValueError(f"Campaign {campaign_id!r} is not in scenario {scenario_id!r}")
    events = store.event_rows(campaign_id)
    rolls = store.roll_rows(campaign_id)
    actions = store.load_action_log(campaign_id)
    pin = store.load_scenario_version(c.scenario_revision) if c.scenario_revision else None
    doc = pin["document"] if pin else {}
    observed = {e["type"] for e in events}
    manifest = feature_manifest(
        doc, c.ruleset, observed_event_types=observed,
    )
    place_names = _location_names(doc)
    path = []
    for e in events:
        if e["type"] in ("move", "arrive"):
            to = (e.get("payload") or {}).get("to") or (e.get("payload") or {}).get("location")
            if to:
                path.append({"id": to, "name": place_names.get(to, to), "ts": e["ts"]})
    blocked = [e for e in events if e["type"] == "blocked"]
    timeline = []
    for e in events:
        timeline.append({"kind": "event", "type": e["type"], "ts": e["ts"], "payload": e["payload"]})
    for r in rolls:
        timeline.append({
            "kind": "roll", "type": "roll", "ts": r["ts"],
            "payload": {k: r[k] for k in ("actor", "formula", "total", "purpose", "outcome", "dice")},
        })
    timeline.sort(key=lambda row: row.get("ts") or "")
    chooser = Counter(a.get("chooser") for a in actions if a.get("chooser"))
    det = bool(c.deterministic)
    replayable = bool(det and c.seed is not None and pin and actions)
    header = {
        "id": c.id,
        "outcome": _outcome(c.status, victory="victory" in observed, death="death" in observed),
        "status": c.status,
        "play_source": c.play_source,
        "deterministic": det,
        "seed": c.seed,
        "scenario_revision": c.scenario_revision,
        "revision_short": (c.scenario_revision or "")[:8],
        "created_at": c.created_at,
        "updated_at": c.updated_at,
        "last_location": c.current_location,
        "last_location_name": place_names.get(c.current_location or "", c.current_location),
        "replayable": replayable,
    }
    return {
        "header": header,
        "manifest": manifest,
        "path": path,
        "timeline": timeline,
        "blocked": blocked,
        "rolls": rolls,
        "actions": actions,
        "objectives": c.objectives,
        "chooser": dict(chooser),
        "compare": _compare_routes(path, cohort.get("routes") if cohort else None),
        "edited_since": bool(
            cohort and cohort.get("filter", {}).get("live_mismatch")
        ),
    }


def _compare_routes(path: list[dict], routes: list[dict] | None) -> list[dict]:
    if not isinstance(routes, list):
        return []
    reached = {p["id"] for p in path}
    return [
        {"panel": "routes", "id": route["id"], "name": route["name"], "cohort_rate": route["rate"],
         "note": f"reached {route['name']} — {route['rate']}% of filtered runs"}
        for route in routes if route["id"] in reached
    ]


def _cohort_routes(store: StateStore, scope: _RunFilter, doc: dict) -> list[dict]:
    """Dossier comparison needs only route evidence, never the dashboard/grid."""
    where, params = scope.where()
    reached: dict[str, set] = defaultdict(set)
    n = 0
    native = _native_store(store)
    location_rows = (
        json.loads(native.stats_cohort_locations(_filter_payload(scope)))
        if native is not None
        else store.conn.execute(
            f"SELECT c.id, c.current_location FROM campaigns c WHERE {where}", params,
        )
    )
    for row in location_rows:
        reached[row["current_location"]].add(row["id"])
        n += 1
    for event in _panel_events(store, scope, ["move", "arrive"]) if n else ():
        payload = json.loads(event["payload"] or "{}")
        if isinstance(payload, dict):
            for place in (payload.get("to"), payload.get("location")):
                if isinstance(place, str):
                    reached[place].add(event["campaign_id"])
    return _routes(doc, n, reached)


# --------------------------------------------------------------------------- #
# Replay
# --------------------------------------------------------------------------- #
def seated_spec(engine: Engine, spec: dict, *, expect_ok: bool = True) -> dict:
    """Replay a seated answer against the decision this reconstruction just opened.

    The live ticket is random. The option index in the logged action is the choice.
    A rejected answer keeps the ticket it named, so a stale ticket is not applied
    to the decision that is open now.
    """
    spec = dict(spec or {})
    action = spec.get("action")
    if spec.get("type") != "kernel_action" or not isinstance(action, str) or not action.startswith("answer-"):
        return spec
    if not expect_ok:
        return spec
    pending = {}
    state = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else {}
    if isinstance(state.get("pending"), dict):
        pending = state["pending"]
    decision = pending.get("decision")
    index = action.rsplit("-", 1)[-1]
    if not decision or not index.isdigit():
        return spec
    spec["action"] = f"answer-{decision}-{int(index)}"
    return spec


def _pending_view(pending) -> dict | None:
    """The open interaction, without the random decision ticket."""
    if not isinstance(pending, dict):
        return None
    session = pending.get("session") if isinstance(pending.get("session"), dict) else {}
    pause = session.get("pause") if isinstance(session.get("pause"), dict) else {}
    return {
        "actor": pending.get("actor"),
        "name": pending.get("name"),
        "draws": pending.get("draws") or [],
        "kind": pause.get("kind"),
        "prompt": pause.get("prompt"),
        "participant": pause.get("participant"),
        "automation": pause.get("automation"),
        "options": pause.get("options"),
        "projection": session.get("projection") or [],
    }


def _offer_id(action_id) -> str:
    """Drop the random decision ticket. The option index is the choice."""
    text = str(action_id or "")
    index = text.rsplit("-", 1)[-1]
    if text.startswith("answer-") and index.isdigit():
        return f"answer-{index}"
    return text


def _entity_view(campaign) -> dict:
    """Mutable character state. Hit points and the rest of the sheet live here."""
    return {
        entity.id: {
            "kind": entity.kind,
            "name": entity.name,
            "data": entity.data,
        }
        for entity in sorted(campaign.entities.values(), key=lambda entity: entity.id)
    }


def _offers(campaign, *, raw=False) -> dict:
    """What each player can do, including actions the table is currently withholding."""
    runtime = campaign.runtime if isinstance(campaign.runtime, dict) else {}
    document = runtime.get("document") if runtime.get("kind") == "procedures" else None
    if not isinstance(document, dict) and campaign.procedure_state:
        from .wave3_play import procedure_document
        document = procedure_document(runtime)
    if not isinstance(document, dict):
        return {}
    from . import core_bridge
    from .procedure_play import panel

    host = type("Host", (), {})()
    host.procedure_doc = document
    host.campaign = campaign
    host.roller = None
    offers = {}
    for entity in sorted(campaign.entities.values(), key=lambda entity: entity.id):
        if entity.kind != "pc":
            continue
        try:
            view = panel(host, entity)
        except core_bridge.SheetBindingError:
            # Logging a refusal must not expose another seat's private binding.
            # Keep an invalid seat distinct from one with no legal actions.
            offers[entity.id] = {"waiting": "INVALID_SHEET_BINDING", "actions": [],
                                 "resources": [], "tracks": []}
            continue
        offers[entity.id] = {
            "waiting": view.get("waiting") or "",
            "actions": [
                {"id": row.get("id") if raw else _offer_id(row.get("id")), "blocked": row.get("blocked") or ""}
                for row in view.get("actions") or []
            ],
            "resources": view.get("resources") or [],
            "tracks": view.get("tracks") or [],
        }
    return offers


def _seat_views(campaign) -> dict:
    """Each seat's procedure projection. A hidden value is absent, not blanked."""
    state = campaign.procedure_state if isinstance(campaign.procedure_state, dict) else {}
    pending = state.get("pending") if isinstance(state.get("pending"), dict) else {}
    session = pending.get("session") if isinstance(pending.get("session"), dict) else {}
    if not session:
        return {}
    frames = session.get("frames") or []
    top = frames[-1] if frames else {}
    result = {
        "session": session,
        "events": session.get("events") or [],
        "outputs": top.get("outputs") or {},
    }
    from .procedures import view

    people = [
        entity.id
        for entity in sorted(campaign.entities.values(), key=lambda entity: entity.id)
        if entity.kind == "pc"
    ]
    return {who: view(result, who) for who in [*people, "gm"]}


def seated_fingerprint(campaign) -> dict:
    """The seated result a replay must reproduce. Tickets and timestamps stay out."""
    from . import core_bridge

    if core_bridge.rust_available():
        return core_bridge.fingerprint(_fingerprint_snapshot(campaign))
    return _legacy_fingerprint(campaign)


_MINTED_FACT = re.compile(r"f_[0-9a-f]{12}")
_TICKET = re.compile(r"([a-z]+)_[0-9a-f]{12}")


def _fact_identity(fact) -> str:
    """An authored fact by its id, and one the table recorded by what it says.

    The table mints a random ticket for a note it writes during play. A replay
    mints another, so the ticket is not part of the seated result.
    """
    if _MINTED_FACT.fullmatch(str(fact.id)):
        return f"{fact.kind}:{fact.text}"
    return fact.id


def _without_tickets(value):
    """Entity data with each random blow, roll, or note ticket cut to its kind."""
    if isinstance(value, dict):
        return {key: _without_tickets(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_without_tickets(item) for item in value]
    if isinstance(value, str):
        ticket = _TICKET.fullmatch(value)
        return ticket.group(1) if ticket else value
    return value


def _fingerprint_snapshot(campaign) -> dict:
    """Raw campaign rows. Rust decides the canonical fingerprint."""
    state = campaign.procedure_state if isinstance(campaign.procedure_state, dict) else {}
    pending = state.get("pending") if isinstance(state.get("pending"), dict) else {}
    session = pending.get("session") if isinstance(pending.get("session"), dict) else {}
    frames = session.get("frames") or []
    top = frames[-1] if frames else {}
    people = [
        entity.id
        for entity in campaign.entities.values()
        if entity.kind == "pc"
    ]
    return {
        "state": dict(state, executor=_fingerprint_executor(campaign, state)),
        "rolls": [
            {
                "actor": record.actor,
                "formula": record.formula,
                "total": record.total,
                "dice": list(record.dice),
                "purpose": record.purpose,
                "outcome": record.outcome,
            }
            for record in campaign.roll_log
        ],
        "facts": [
            {"id": _fact_identity(fact), "known_by": list(fact.known_by or [])}
            for fact in campaign.facts
        ],
        "inventories": [
            {"id": entity.id, "items": list(entity.inventory or [])}
            for entity in campaign.entities.values()
        ],
        "entities": [
            {"id": entity.id, "kind": entity.kind, "name": entity.name,
             "data": _without_tickets(entity.data)}
            for entity in campaign.entities.values()
        ],
        "offers": _offers(campaign, raw=True),
        "seat_source": {
            "session": session,
            "events": list(session.get("events") or []),
            "outputs": dict(top.get("outputs") or {}),
            "people": people,
        },
    }


def _legacy_fingerprint(campaign) -> dict:
    """Used only when the Rust core is not installed."""
    state = campaign.procedure_state if isinstance(campaign.procedure_state, dict) else {}
    rolls = [
        {
            "actor": record.actor,
            "formula": record.formula,
            "total": record.total,
            "dice": list(record.dice),
            "purpose": record.purpose,
            "outcome": record.outcome,
        }
        for record in campaign.roll_log
    ]
    facts = [
        [_fact_identity(fact), sorted(fact.known_by or [])]
        for fact in sorted(campaign.facts, key=_fact_identity)
    ]
    inventories = {
        entity.id: list(entity.inventory or [])
        for entity in sorted(campaign.entities.values(), key=lambda entity: entity.id)
    }
    return {
        "values": state.get("values") or {},
        "done_procs": list(state.get("done_procs") or []),
        "conditions": state.get("conditions") or [],
        "effects": state.get("effects") or [],
        "zones": state.get("zones") or {},
        "fired": state.get("fired") or [],
        "unlocked": state.get("unlocked") or [],
        "ended": state.get("ended") or [],
        "revealed": state.get("revealed") or {},
        "executor": _fingerprint_executor(campaign, state),
        "pending": _pending_view(state.get("pending")),
        "inventories": inventories,
        "entities": _entity_view(campaign),
        "offers": _offers(campaign),
        "seats": _seat_views(campaign),
        "rolls": rolls,
        "facts": facts,
    }


def _fingerprint_executor(campaign, state):
    """The executor a table plays on, including one it has not saved yet.

    An attack can be logged before the first procedure command records the pin.
    Replay starts with that pin, so an absent one means the same executor.
    """
    runtime = campaign.runtime if isinstance(campaign.runtime, dict) else {}
    if runtime.get("kind") != "procedures" or state.get("executor"):
        return state.get("executor")
    from . import procedure_play

    return procedure_play._executor_pin(state)


def _same_fingerprint(left, right) -> bool:
    """Rust decides the comparison when the core is installed."""
    from . import core_bridge

    if core_bridge.rust_available():
        return bool(core_bridge.compare_state(left, right).get("same"))
    return json.dumps(left, sort_keys=True, default=str) == json.dumps(
        right, sort_keys=True, default=str,
    )


def open_replay(store: StateStore, campaign, *, persist: bool = False) -> Engine:
    """A fresh table on the pinned scenario, pinned runtime, and seed."""
    pin = store.load_scenario_version(campaign.scenario_revision) if campaign.scenario_revision else None
    if not pin:
        raise ValueError("Pinned scenario version is missing")
    scenario = Scenario.from_dict(pin["document"])
    # Historical tables without a snapshot must not pick up a newly published check.
    pinned_runtime = deepcopy(campaign.runtime) if isinstance(campaign.runtime, dict) else {"kind": "legacy"}
    rebuilt = scenario.build_campaign(
        new_id("replay"), seed=campaign.seed, pinned_runtime=pinned_runtime,
    )
    rebuilt.seed = campaign.seed
    rebuilt.deterministic = True
    rebuilt.scenario_revision = campaign.scenario_revision
    roller = Roller(seed=campaign.seed)
    if persist:
        store.create_campaign(rebuilt)
        return Engine(rebuilt, store=store, roller=roller, persist=True)
    return Engine(rebuilt, store=None, roller=roller, persist=False)


def replay_playthrough(store: StateStore, campaign_id: str) -> dict[str, Any]:
    from . import core_bridge

    c = store.load_campaign(campaign_id)
    if not c.deterministic or c.seed is None:
        return {"ok": False, "reason": "non_deterministic",
                "message": "Live dice — not deterministically replayable"}
    pin = store.load_scenario_version(c.scenario_revision) if c.scenario_revision else None
    if not pin:
        return {"ok": False, "reason": "missing_version",
                "message": "Pinned scenario version is missing"}
    actions = store.load_action_log(campaign_id)
    if not actions:
        return {"ok": False, "reason": "empty_action_log",
                "message": "No action log to replay"}
    # Do not pollute playthrough list: persist=False during replay.
    engine = open_replay(store, c, persist=False)
    state = c.procedure_state if isinstance(c.procedure_state, dict) else {}
    pending = state.get("pending") if isinstance(state.get("pending"), dict) else {}
    runtime = c.runtime if isinstance(c.runtime, dict) else {}
    # These pins sit beside a check pin. The first owned command names the
    # executor, so an earlier catalog command was recorded without one.
    nested = any(isinstance(runtime.get(name), dict) for name in ("procedures", "dicebound"))
    seated = (
        runtime.get("kind") == "procedures"
        or bool(state)
        or pending.get("kind") == "waiting_roll"
    )
    if runtime.get("kind") == "procedures" or (state.get("executor") and not nested):
        from . import procedure_play

        try:
            procedure_play.seed_replay_executor(engine, c)
        except EngineError as exc:
            return {
                "ok": False,
                "reason": "executor_incompatible",
                "message": str(exc),
                "final_location": engine.campaign.current_location,
                "expected_location": c.current_location,
                "status": engine.campaign.status,
                "divergences": [{"note": str(exc)}],
            }
    elif (nested or state) and pending.get("kind") != "waiting_roll":
        # A catalog check can land before the first leftover pins an executor.
        engine.campaign.procedure_state = {}
    # Host applies each logged command so the roller stream matches (R5).
    # Rust owns the walk: `replay_traverse` steps the apply results in seq order
    # and returns the close verdict.
    steps = []
    divergences = []
    for entry in actions:
        spec = seated_spec(engine, entry.get("spec") or {}, expect_ok=bool(entry.get("ok", True)))
        expect_ok = bool(entry.get("ok", True))
        error = None
        unexpected = False
        receipt = entry.get("receipt") if isinstance(entry.get("receipt"), dict) else {}
        engine.stop_at_roll_pause = receipt.get("status") == "waiting_roll"
        try:
            execute_action(spec, engine)
            unexpected = not expect_ok
        except EngineError as exc:
            if expect_ok:
                error = str(exc)
        finally:
            engine.stop_at_roll_pause = False
        step = {
            "seq": entry.get("seq"),
            "spec": spec,
            "expect_ok": expect_ok,
            "error": error,
            "succeeded_unexpectedly": unexpected,
            "seated": seated,
            "actual": seated_fingerprint(engine.campaign) if seated else None,
            "recorded": entry.get("state"),
        }
        if core_bridge.rust_available():
            steps.append(step)
        else:
            divergences.extend(_legacy_step(entry, spec, expect_ok, error, unexpected, seated, engine))
    close = {
        "divergences": divergences,
        "final_location": engine.campaign.current_location,
        "expected_location": c.current_location,
        "status": engine.campaign.status,
        "seated": seated,
        "actual": seated_fingerprint(engine.campaign) if seated else None,
        "recorded": seated_fingerprint(c) if seated else None,
    }
    if core_bridge.rust_available():
        return core_bridge.replay_traverse(steps, close)
    return _legacy_close(engine, c, divergences, seated)


def _legacy_step(entry, spec, expect_ok, error, unexpected, seated, engine) -> list:
    divergences = []
    if error and expect_ok:
        divergences.append({
            "seq": entry.get("seq"),
            "note": f"expected success but failed: {error}",
            "spec": spec,
        })
    elif unexpected:
        divergences.append({
            "seq": entry.get("seq"),
            "note": "expected failure but action succeeded",
            "spec": spec,
        })
    recorded = entry.get("state")
    if seated and recorded is not None and not _same_fingerprint(
        seated_fingerprint(engine.campaign), recorded,
    ):
        divergences.append({
            "seq": entry.get("seq"),
            "note": "seated state diverged after this command",
        })
    return divergences


def _legacy_close(engine, campaign, divergences, seated) -> dict:
    final_loc = engine.campaign.current_location
    ok = final_loc == campaign.current_location and not divergences
    if final_loc != campaign.current_location:
        divergences.append({
            "note": f"location {final_loc!r} != recorded {campaign.current_location!r}",
        })
    if seated and not _same_fingerprint(seated_fingerprint(engine.campaign), seated_fingerprint(campaign)):
        ok = False
        divergences.append({"note": "seated state diverged"})
    return {
        "ok": ok,
        "reason": None if ok else "diverged",
        "final_location": final_loc,
        "expected_location": campaign.current_location,
        "status": engine.campaign.status,
        "divergences": divergences,
    }


# --------------------------------------------------------------------------- #
# CLI (Studio invoke)
# --------------------------------------------------------------------------- #
_QUERY_COMMANDS = ("dashboard", "dossier")
_CLI_COMMANDS = (*_QUERY_COMMANDS, "list", "replay", "versions", "manifest", "batch")
_DEFAULT_ROOT = paths.scenarios_dir()


def _load_scenario_arg(path: str | None, scenario_id: str | None, root: Path) -> Scenario:
    if path:
        return load_scenario(path)
    if scenario_id:
        for candidate in sorted(root.glob("*.yaml")) + sorted(root.glob("*.yml")):
            try:
                sc = load_scenario(str(candidate))
            except Exception:
                continue
            if sc.id == scenario_id:
                return sc
        raise SystemExit(f"No scenario file for id {scenario_id!r} under {root}")
    raise SystemExit("Provide --scenario path or --scenario-id")


class _WorkerScenarioLoader:
    """Cache one explicit scenario path; ID lookup still checks the current directory."""

    def __init__(self) -> None:
        self._entry = None

    @staticmethod
    def _stat(path: Path) -> tuple[int, int, int, int, int] | None:
        try:
            stat = path.stat()
        except FileNotFoundError:
            return None
        return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns

    def __call__(self, path: str | None, scenario_id: str | None, root: Path) -> Scenario:
        if not path:
            return _load_scenario_arg(path, scenario_id, root)
        file = Path(path).absolute()
        signature = self._stat(file)
        if self._entry and self._entry[:2] == (file, signature):
            _, _, journal, journal_signature, scenario = self._entry
            if journal is None or journal_signature == self._stat(journal):
                return scenario

        started = time.time_ns()
        scenario = _load_scenario_arg(path, scenario_id, root)
        # Match load_scenario's sibling-journal lookup, including symlinked
        # scenario files (the journal is relative to the given path, not its target).
        relative = str(scenario.raw.get("journal_file") or "").strip()
        journal = Path(os.path.abspath(path)).parent / relative if relative else None
        journal_signature = self._stat(journal) if journal is not None else None
        # Don't cache a document when an input changed while it was loading.
        if signature == self._stat(file) and (
            journal is None or (journal_signature is not None and journal_signature[-1] < started)
        ):
            self._entry = (file, signature, journal, journal_signature, scenario)
        return scenario


def _add_request_arguments(p: argparse.ArgumentParser) -> None:
    p.add_argument("--scenario", help="Scenario YAML path")
    p.add_argument("--scenario-id", help="Scenario id to resolve under --root")
    p.add_argument("--campaign", help="Campaign id for dossier/replay/dashboard focus")
    p.add_argument("--source", default="all")
    p.add_argument("--revision", default=None)
    p.add_argument(
        "--dice",
        choices=["all", "det", "live"],
        default="all",
        help="Restrict dashboard/list/dossier comparison to deterministic or live-dice runs",
    )
    p.add_argument(
        "--omit-playthroughs", action="store_true",
        help="Skip the dashboard playthrough grid; dossier never needs it",
    )
    p.add_argument("--no-compare", action="store_true", help="Skip dossier cohort comparison")
    p.add_argument("--n-det", type=int, default=5)
    p.add_argument("--n-live", type=int, default=5)
    p.add_argument("--step-cap", type=int, default=80)
    p.add_argument("--no-llm", action="store_true")


def _run_command(
    store: StateStore, args: argparse.Namespace, root: Path,
    load: Callable[[str | None, str | None, Path], Scenario] = _load_scenario_arg,
) -> dict | list:
    if args.cmd == "batch":
        scenario = load(args.scenario, args.scenario_id, root)
        manifest = feature_manifest(scenario.raw, scenario.ruleset)
        return run_automated_playtests(
            scenario, store, n_det=args.n_det, n_live=args.n_live,
            step_cap=args.step_cap, use_llm=not args.no_llm, manifest=manifest,
        )

    doc = None
    sid = args.scenario_id
    # A lightweight dossier is pinned to the run, so it only needs the ID
    # for scope validation, not the current YAML or any cohort aggregates.
    pinned_dossier = args.cmd == "dossier" and args.no_compare and sid
    # A replay is pinned too. It plays the version the game started from.
    pinned = pinned_dossier or args.cmd == "replay"
    if not pinned and (args.scenario or sid):
        scenario = load(args.scenario, sid, root)
        doc = scenario.raw
        sid = scenario.id
    if args.cmd == "manifest":
        return feature_manifest(doc, sid and (doc or {}).get("ruleset"))
    if not sid:
        raise SystemExit("--scenario-id or --scenario required")

    deterministic = {"det": True, "live": False, "all": None}[args.dice]
    source = None if args.source == "all" else args.source
    if args.cmd == "dashboard":
        return scenario_dashboard(
            store, sid, doc, source=source, revision=args.revision, deterministic=deterministic,
            campaign_id=args.campaign, live_revision=store.content_revision(doc) if doc else None,
            omit_playthroughs=args.omit_playthroughs,
        )
    if args.cmd == "list":
        return list_playthroughs(
            store, sid, source=source, revision=args.revision, deterministic=deterministic,
        )
    if args.cmd == "versions":
        return store.list_scenario_versions(sid)
    if not args.campaign:
        raise SystemExit("--campaign required")
    if args.cmd == "dossier":
        dossier = playthrough_dossier(store, args.campaign, scenario_id=sid)
        if not args.no_compare and dossier["path"] and doc and doc.get("locations"):
            scope = _RunFilter(sid, source, args.revision, deterministic)
            dossier["compare"] = _compare_routes(dossier["path"], _cohort_routes(store, scope, doc))
        return dossier
    return replay_playthrough(store, args.campaign)


@contextmanager
def _read_snapshot(store: StateStore) -> Iterator[None]:
    """Keep multi-query responses consistent without holding snapshots while idle."""
    native = _native_store(store)
    if native is not None:
        native.begin_read()
        try:
            yield
        finally:
            native.rollback()
        return
    store.conn.execute("BEGIN")
    try:
        yield
    finally:
        store.conn.rollback()


class _WorkerParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def _worker(db: str, root: Path) -> None:
    parser = _WorkerParser(add_help=False, allow_abbrev=False)
    parser.add_argument("--cmd", required=True, choices=_QUERY_COMMANDS)
    _add_request_arguments(parser)
    load = _WorkerScenarioLoader()
    store = None
    identity = None
    output = sys.stdout
    try:
        for line in sys.stdin:
            try:
                request = json.loads(line)
                if not isinstance(request, list) or not all(isinstance(arg, str) for arg in request):
                    raise ValueError("Request must be a JSON array of strings")
                args = parser.parse_args(request)
                # Don't claim the real path before Studio creates it. Re-check
                # identity on each request so creation/replacement picks up the
                # new file. Ordinary batch/live commits reuse the same handle.
                new_identity = None
                if db != ":memory:":
                    try:
                        stat = Path(db).stat()
                    except FileNotFoundError:
                        pass
                    else:
                        new_identity = stat.st_dev, stat.st_ino
                with redirect_stdout(sys.stderr):
                    if store is None or new_identity != identity:
                        if store is not None:
                            store.close()
                            store = None
                        store = StateStore(db if new_identity is not None else ":memory:",
                                           enable_mirror=False)
                        identity = new_identity
                    with _read_snapshot(store):
                        value = _run_command(store, args, root, load)
                response = json.dumps({"ok": True, "value": value}, allow_nan=False)
            except (Exception, SystemExit) as exc:
                response = json.dumps({"ok": False, "error": str(exc)})
            try:
                print(response, file=output, flush=True)
            except BrokenPipeError:
                # Studio can exit while a dashboard query is still running.
                return
    finally:
        if store is not None:
            store.close()


def main(argv: list[str] | None = None) -> None:
    p = argparse.ArgumentParser(description="Playtest Stats query / batch / replay")
    p.add_argument("--db", required=True, help="Path to studio.sqlite")
    p.add_argument("--root", type=Path, default=_DEFAULT_ROOT)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--cmd", choices=_CLI_COMMANDS)
    mode.add_argument("--worker", action="store_true", help="Serve dashboard/dossier JSON lines")
    _add_request_arguments(p)
    args = p.parse_args(argv)

    if args.worker:
        _worker(args.db, args.root)
        return
    with StateStore(args.db, enable_mirror=args.cmd == "batch") as store:
        if args.cmd == "batch":
            result = _run_command(store, args, args.root)
        else:
            with _read_snapshot(store):
                result = _run_command(store, args, args.root)
        json.dump(result, sys.stdout)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, KeyError, sqlite3.Error) as err:
        raise SystemExit(str(err)) from None
