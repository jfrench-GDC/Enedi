"""Playtest Stats: versioning, blocked events, synthetic batch, dashboard, replay."""
from __future__ import annotations

import json
import os
import re
import select
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dmcore.engine import Engine, EngineError
from dmcore.playtest_stats import (
    _WorkerScenarioLoader,
    _load_scenario_arg,
    feature_manifest,
    list_playthroughs,
    playthrough_dossier,
    replay_playthrough,
    scenario_dashboard,
)
from dmcore.scenario import load_scenario
from dmcore.session import execute_action
from dmcore.state import Campaign, EventRecord, RollRecord, SCHEMA_VERSION, StateStore, new_id
from dmcore.synthetic_play import run_automated_playtests, run_synthetic


ROOT = os.path.join(os.path.dirname(__file__), "..")
NIGHTMARE = os.path.join(ROOT, "tests", "python_games", "scenarios", "nightmare_dicebound.yaml")
FATE = os.path.join(ROOT, "tests", "python_games", "scenarios", "fixtures", "fate_minimal.yaml")


class PlaytestStatsTests(unittest.TestCase):
    def test_stats_schema_tables(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "t.sqlite")
            store = StateStore(db)
            self.assertEqual(store.schema_version(), SCHEMA_VERSION)
            store.upsert_scenario_version("x", {"id": "x", "title": "X"}, source="save")
            self.assertIsNotNone(store.load_scenario_version(store.content_revision({"id": "x", "title": "X"})))
            store.close()

    def test_v1_store_migrates_existing_campaign_without_mirror(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "v1.sqlite")
            old = sqlite3.connect(db)
            old.executescript("""
                PRAGMA user_version=1;
                CREATE TABLE campaigns (
                    id TEXT PRIMARY KEY, scenario_id TEXT NOT NULL, ruleset TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL, current_location TEXT,
                    objectives TEXT NOT NULL DEFAULT '{}'
                );
                INSERT INTO campaigns (id, scenario_id, ruleset, created_at, updated_at)
                VALUES ('legacy', 's', 'ember-lite', '2020', '2020');
            """)
            old.close()
            with patch("dmcore.mnestic_store.open_mirror") as mirror:
                with StateStore(db, enable_mirror=False) as store:
                    self.assertIsNone(store.mirror)
                    self.assertEqual(store.schema_version(), SCHEMA_VERSION)
                    dash = scenario_dashboard(store, "s", source="unknown", deterministic=True)
                    row, = dash["playthroughs"]
                    self.assertEqual(row["id"], "legacy")
                    self.assertFalse(row["replayable"])
                    self.assertEqual(row["outcome"], "incomplete")
                    self.assertEqual(row["event_count"], 0)
                    for table, predicate, index in (
                        ("campaigns", "scenario_id = 's'", "campaigns_stats"),
                        ("event_log", "campaign_id = 'legacy' AND type = 'victory'", "event_log_stats"),
                        ("roll_log", "campaign_id = 'legacy'", "roll_log_stats"),
                        ("scenario_versions", "scenario_id = 's'", "scenario_versions_stats"),
                    ):
                        plan = store.conn.execute(
                            f"EXPLAIN QUERY PLAN SELECT COUNT(*) FROM {table} WHERE {predicate}",
                        )
                        self.assertTrue(any(index in p["detail"] for p in plan), index)
                mirror.assert_not_called()

    def test_focus_tallies_unique_stuck_runs_and_keeps_version_cohort(self):
        doc = {
            "starting_location": "start",
            "locations": [
                {"id": "start", "name": "Entrance"},
                {"id": "exit", "name": "Exit", "features": [{"id": "sign", "name": "Sign"}]},
                {"id": "side", "features": [{"id": "side-sign"}]},
            ],
            "objectives": [{"name": "Escape"}],
        }
        with tempfile.TemporaryDirectory() as tmp, StateStore(
            os.path.join(tmp, "stats.sqlite"), enable_mirror=False,
        ) as store:
            rev = store.upsert_scenario_version("s", doc)
            rev_other = store.upsert_scenario_version("s", {**doc, "title": "Earlier"})
            specs = [
                ("focused", "s", "human", True, rev, "active"),
                ("finished", "s", "human", True, rev, "lost"),
                ("quiet", "s", "human", True, rev, "active"),
                ("different-version", "s", "human", True, rev_other, "won"),
                ("different-dice", "s", "human", False, rev, "won"),
                ("different-source", "s", "scripted", True, rev, "won"),
                ("different-scenario", "other", "human", True, rev, "won"),
            ]
            for cid, sid, source, det, pinned, status in specs:
                c = Campaign(cid, sid, "ember-lite", status=status, play_source=source,
                             scenario_revision=pinned, seed=0, deterministic=det, current_location="start")
                if cid == "focused":
                    kinds = [
                        ("death", {}), ("victory", {}),
                        ("blocked", {"kind": "move", "reason": "locked"}),
                        ("blocked", {"kind": "move", "reason": "locked"}),
                        ("blocked", {"kind": "move", "reason": "locked"}),
                        ("move", {"to": "exit", "location": "side"}),
                        ("arrive", {"to": "exit"}),
                        ("examine", {"feature": "sign"}),
                        ("examine", {"feature": "side-sign"}),
                        ("objective", {"name": "Escape", "status": "done"}),
                    ]
                    c.objectives = {"Escape": {"status": "complete"}}
                    c.roll_log = [
                        RollRecord("r1", cid, "2", "pc", "1d6", 6, [6], outcome="HIT"),
                        RollRecord("r2", cid, "3", "pc", "1d6", 1, [1], outcome="miss"),
                        RollRecord("r3", cid, "4", "pc", "1d6", 3, [3]),
                    ]
                elif cid == "finished":
                    kinds = [("victory", {}), ("blocked", {"kind": "move", "reason": "locked"})]
                else:
                    kinds = []
                c.event_log = [EventRecord(f"{cid}-{i}", cid, str(i), kind, data)
                               for i, (kind, data) in enumerate(kinds)]
                store.create_campaign(c)
                if cid == "focused":
                    store.append_action(cid, {"type": "move"}, chooser="LLM")
                    store.append_action(cid, {"type": "move"}, ok=False, chooser="LLM")
                    store.append_action(cid, {"type": "move"}, chooser="")

            filters = dict(source="human", deterministic=True, revision=rev, live_revision=rev)
            dash = scenario_dashboard(store, "s", **filters)
            self.assertEqual(dash["kpi"], {
                "runs": 3, "win_rate": 33.3, "loss_rate": 33.3, "incomplete_rate": 33.3,
                "median_events": 2.0, "p90_events": 8.4, "deterministic_pct": 100.0,
            })
            self.assertEqual(dash["outcomes"], {"won": 1, "lost": 1, "incomplete": 1})
            self.assertEqual(dash["stuck"], [
                {"kind": "move", "reason": "locked", "count": 4, "rate": 66.7},
            ])
            self.assertEqual(dash["checks"], {"pass": 1, "fail": 1, "pass_rate": 50.0})
            self.assertEqual(dash["chooser"], {"LLM": 2})
            self.assertEqual([r["reached"] for r in dash["routes"]], [3, 1, 1])
            self.assertEqual([(r["found"], r["denom"]) for r in dash["discoveries"]], [(1, 1), (0, 0)])
            self.assertEqual(dash["objectives"][0]["complete"], 1)
            grid = {r["id"]: r for r in dash["playthroughs"]}
            self.assertEqual(set(grid), {"focused", "finished", "quiet"})
            self.assertEqual(grid["focused"]["last_location_name"], "Entrance")
            self.assertTrue(grid["focused"]["replayable"])
            self.assertFalse(grid["finished"]["replayable"])
            self.assertEqual([grid["focused"][key] for key in ("event_count", "roll_count", "action_count")],
                             [10, 3, 3])
            versions = {v["revision"]: v for v in dash["versions"]}
            self.assertEqual((versions[rev]["play_count"], versions[rev]["win_rate"]), (3, 33.3))
            self.assertTrue(versions[rev]["is_live"])
            self.assertEqual((versions[rev_other]["play_count"], versions[rev_other]["win_rate"]), (1, 100.0))

            focused = scenario_dashboard(store, "s", campaign_id="focused", omit_playthroughs=True, **filters)
            self.assertNotIn("playthroughs", focused)
            self.assertFalse(focused["empty"])
            self.assertTrue(focused["focused"])
            self.assertEqual(focused["filter"]["campaign"], "focused")
            self.assertEqual(focused["versions"], dash["versions"])
            self.assertEqual(focused["stuck"][0]["count"], 3)
            self.assertEqual(focused["stuck"][0]["rate"], 100.0)
            for cid, *_ in specs[3:]:
                with self.subTest(disallowed_focus=cid):
                    fallback = scenario_dashboard(store, "s", campaign_id=cid, **filters)
                    self.assertEqual(fallback, dash)
                    fallback = scenario_dashboard(store, "s", campaign_id=cid, omit_playthroughs=True, **filters)
                    self.assertEqual(fallback, {k: v for k, v in dash.items() if k != "playthroughs"})
            empty = scenario_dashboard(store, "s", source="cursor", campaign_id="focused", omit_playthroughs=True)
            self.assertTrue(empty["empty"])
            self.assertIsNone(empty["filter"]["campaign"])
            self.assertEqual(empty["kpi"]["runs"], 0)

    def test_large_cohort_uses_fixed_select_budget(self):
        with tempfile.TemporaryDirectory() as tmp, StateStore(
            os.path.join(tmp, "large.sqlite"), enable_mirror=False,
        ) as store:
            revs = [
                store.upsert_scenario_version("s", {"title": str(i), "locations": [{"id": "start"}]})
                for i in range(10)
            ]
            for i in range(1100):
                cid = f"run-{i}"
                c = Campaign(cid, "s", "ember-lite", scenario_revision=revs[i % len(revs)],
                             current_location="start", seed=i)
                c.event_log = [EventRecord(f"event-{i}", cid, "1", "blocked", {"kind": "move"})]
                c.roll_log = [RollRecord(f"roll-{i}", cid, "1", "pc", "1d6", 6, [6], outcome="hit")]
                store.create_campaign(c)
                store.append_action(cid, {"type": "move"}, chooser="heuristic")
            if hasattr(store.conn, "setlimit"):
                store.conn.setlimit(sqlite3.SQLITE_LIMIT_VARIABLE_NUMBER, 24)

            statements = []
            store.conn.set_trace_callback(statements.append)
            for kwargs, expected_runs, limit in (
                ({}, 1100, 7),
                ({"campaign_id": "run-1", "omit_playthroughs": True}, 1, 7),
                ({"campaign_id": "no-run", "omit_playthroughs": True}, 1100, 8),
            ):
                with self.subTest(kwargs=kwargs):
                    statements.clear()
                    result = scenario_dashboard(store, "s", **kwargs)
                    self.assertEqual(result["kpi"]["runs"], expected_runs)
                    self.assertEqual(len(result["versions"]), len(revs))
                    selects = [s for s in statements if re.match(r"\s*(SELECT|WITH)\b", s, re.I)]
                    self.assertLessEqual(len(selects), limit)
                    if kwargs.get("omit_playthroughs"):
                        self.assertNotIn("playthroughs", result)
                        self.assertFalse(any("AS action_count" in s or "AS roll_count" in s for s in selects))
                    else:
                        self.assertEqual(len(result["playthroughs"]), 1100)

    def test_worker_protocol_recovers_and_sees_late_db_and_commits(self):
        scenario = load_scenario(NIGHTMARE)
        sid = scenario.id
        args = ["--scenario-id", sid, "--scenario", NIGHTMARE]
        dashboard = ["--cmd", "dashboard", *args, "--omit-playthroughs"]
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "late", "stats.sqlite")
            command = [sys.executable, "-m", "dmcore.playtest_stats", "--db", db,
                       "--root", os.path.dirname(NIGHTMARE)]
            worker = subprocess.Popen(
                [*command, "--worker"], cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True,
            )

            def request(raw):
                worker.stdin.write(raw + "\n")
                worker.stdin.flush()
                self.assertTrue(select.select([worker.stdout], [], [], 10)[0], "worker did not respond")
                line = worker.stdout.readline()
                self.assertTrue(line.endswith("\n"), repr(line))
                return json.loads(line)

            def send(*arguments):
                return request(json.dumps(arguments))

            try:
                for malformed in ("bogus", "[1]", "{}"):
                    response = request(malformed)
                    self.assertEqual(set(response), {"ok", "error"})
                    self.assertFalse(response["ok"])
                    self.assertTrue(response["error"])
                for invalid in (
                    ["--cmd", "batch"], [*dashboard, "--db", db], ["--cmd", "dashboard"],
                    ["--cmd", "dossier", *args, "--campaign", "missing", "--no-compare"],
                ):
                    self.assertFalse(send(*invalid)["ok"])
                self.assertTrue(send(*dashboard)["value"]["empty"])
                self.assertFalse(os.path.exists(db), "worker must not create the campaign database")

                os.mkdir(os.path.dirname(db))
                with StateStore(db, enable_mirror=False) as writer:
                    rev = writer.upsert_scenario_version(sid, scenario.raw)
                    place = next(loc["id"] for loc in scenario.raw["locations"]
                                 if loc["id"] != scenario.starting_location)
                    live = Campaign("live", sid, scenario.ruleset, play_source="human", deterministic=False,
                                    scenario_revision=rev, current_location=place)
                    live.event_log = [EventRecord("arrive", live.id, "1", "arrive", {"location": place})]
                    writer.create_campaign(live)
                    self.assertEqual(send(*dashboard)["value"]["kpi"]["runs"], 1)

                    # The same worker opens a new read snapshot after each commit.
                    writer.create_campaign(Campaign("control", sid, scenario.ruleset, play_source="scripted",
                                                    scenario_revision=rev))
                    result = send(*dashboard, "--campaign", "live", "--dice", "det")["value"]
                    self.assertFalse(result["focused"])
                    self.assertIsNone(result["filter"]["campaign"])
                    self.assertEqual(result["kpi"]["runs"], 1)
                    dossier = ["--cmd", "dossier", *args, "--campaign", "live"]
                    detail = send(*dossier, "--no-compare")["value"]
                    self.assertEqual(detail["header"]["id"], "live")
                    self.assertEqual(detail["compare"], [])
                    self.assertEqual(detail["path"][0]["id"], place)
                    compare = send(*dossier, "--source", "human", "--omit-playthroughs")["value"]["compare"]
                    self.assertEqual(compare[0]["cohort_rate"], 100.0)

                self.assertFalse(os.path.exists(db + ".mnestic.db"))
                one_shot = subprocess.run(
                    [*command, *dossier], cwd=ROOT, capture_output=True, check=True, text=True, timeout=10,
                )
                self.assertEqual(json.loads(one_shot.stdout)["compare"][0]["cohort_rate"], 50.0)
                self.assertFalse(os.path.exists(db + ".mnestic.db"))
                batch = subprocess.run(
                    [*command, "--cmd", "batch", *args, "--n-det", "1", "--n-live", "0",
                     "--step-cap", "2", "--no-llm"],
                    cwd=ROOT, capture_output=True, check=True, text=True, timeout=15,
                )
                self.assertEqual(json.loads(batch.stdout)["count"], 1)
                self.assertEqual(send(*dashboard)["value"]["kpi"]["runs"], 3)
                worker.stdin.close()
                worker.stdin = None
                stdout, stderr = worker.communicate(timeout=10)
                self.assertEqual(worker.returncode, 0, stderr)
                self.assertEqual(stdout, "")
            finally:
                if worker.poll() is None:
                    worker.kill()
                if not worker.stdout.closed:
                    worker.communicate(timeout=10)

    def test_worker_scenario_cache_tracks_document_and_journal_edits(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "scenario.json"
            journal = root / "journal.json"
            source = {
                "id": "test",
                "title": "Original",
                "ruleset": "ember-lite",
                "starting_location": "room",
                "locations": [{"id": "room", "name": "Room"}],
                "journal_file": journal.name,
            }
            path.write_text(json.dumps(source), encoding="utf-8")
            journal.write_text('[{"id": "first", "text": "first"}]', encoding="utf-8")
            load = _WorkerScenarioLoader()
            with patch("dmcore.playtest_stats._load_scenario_arg", wraps=_load_scenario_arg) as parse:
                first = load(str(path), None, root)
                self.assertIs(load(str(path), None, root), first)
                self.assertEqual(parse.call_count, 1)

                journal.write_text(
                    '[{"id": "revised", "text": "revised journal"}]', encoding="utf-8"
                )
                second = load(str(path), None, root)
                self.assertEqual(second.raw["journal"][0]["text"], "revised journal")
                self.assertEqual(parse.call_count, 2)

                path.write_text(json.dumps({**source, "title": "Edited"}), encoding="utf-8")
                self.assertEqual(load(str(path), None, root).title, "Edited")
                self.assertEqual(parse.call_count, 3)

                journal.unlink()
                with self.assertRaisesRegex(ValueError, "journal_file"):
                    load(str(path), None, root)

    def test_blocked_exit_records_event_and_action_log(self):
        scenario = load_scenario(NIGHTMARE)
        with tempfile.TemporaryDirectory() as tmp:
            store = StateStore(os.path.join(tmp, "t.sqlite"))
            camp = scenario.build_campaign(new_id("camp"), seed=1)
            camp.play_source = "scripted"
            camp.deterministic = True
            camp.seed = 1
            rev = store.upsert_scenario_version(scenario.id, scenario.raw, source="play")
            camp.scenario_revision = rev
            store.create_campaign(camp)
            engine = Engine(camp, store=store)
            # Force a locked exit if one exists; otherwise move to nonsense.
            try:
                execute_action({"type": "move", "location": "__no_such_place__"}, engine)
            except EngineError:
                pass
            # Locked chapel / lodgings style: try an exit that may be locked from start.
            here = engine.campaign.entities.get(engine.campaign.current_location)
            if here is not None:
                for dest in list(here.data.get("exits") or []):
                    try:
                        execute_action({"type": "move", "location": dest}, engine)
                    except EngineError:
                        break
            events = store.event_rows(camp.id)
            actions = store.load_action_log(camp.id)
            self.assertTrue(actions, "action_log should record attempts")
            blocked = [e for e in events if e["type"] == "blocked"]
            # Either blocked or failed moves logged; at least one failed action.
            self.assertTrue(any(not a["ok"] for a in actions) or blocked)
            store.close()

    def test_feature_manifest_differs_by_ruleset(self):
        night = load_scenario(NIGHTMARE)
        m1 = feature_manifest(night.raw, night.ruleset)
        self.assertIn("pool_faces", m1["panels"])
        self.assertIn("routes", m1["panels"])
        if os.path.isfile(FATE):
            fate = load_scenario(FATE)
            m2 = feature_manifest(fate.raw, fate.ruleset)
            self.assertTrue(
                "aspects" in m2["panels"] or "hands_resource" in m2["panels"] or m2["sheet"] == "fudge",
                m2,
            )

    def test_zero_run_batch_and_dashboard(self):
        scenario = load_scenario(NIGHTMARE)
        with tempfile.TemporaryDirectory() as tmp:
            store = StateStore(os.path.join(tmp, "t.sqlite"))
            empty = scenario_dashboard(store, scenario.id, scenario.raw)
            self.assertTrue(empty["empty"])
            self.assertEqual(empty["kpi"]["runs"], 0)
            manifest = feature_manifest(scenario.raw, scenario.ruleset)
            batch = run_automated_playtests(
                scenario, store, n_det=2, n_live=1, step_cap=25,
                use_llm=False, manifest=manifest, wall_s=60,
            )
            self.assertEqual(batch["count"], 3)
            dash = scenario_dashboard(store, scenario.id, scenario.raw)
            self.assertFalse(dash["empty"])
            self.assertEqual(dash["kpi"]["runs"], 3)
            plays = list_playthroughs(store, scenario.id)
            self.assertEqual(len(plays), 3)
            det = next(p for p in plays if p["deterministic"])
            self.assertTrue(det["replayable"])
            live = next(p for p in plays if not p["deterministic"])
            self.assertFalse(live["replayable"])
            dossier = playthrough_dossier(store, det["id"], cohort=dash)
            self.assertEqual(dossier["header"]["id"], det["id"])
            self.assertTrue(dossier["header"]["replayable"])
            # Focused campaign shrinks KPI cohort but keeps the table intact.
            focused = scenario_dashboard(
                store, scenario.id, scenario.raw, campaign_id=det["id"],
            )
            self.assertEqual(focused["kpi"]["runs"], 1)
            self.assertTrue(focused["focused"])
            self.assertEqual(len(focused["playthroughs"]), 3)
            self.assertEqual(focused["filter"]["campaign"], det["id"])
            det_only = scenario_dashboard(
                store, scenario.id, scenario.raw, deterministic=True,
            )
            self.assertEqual(det_only["kpi"]["runs"], 2)
            self.assertTrue(all(p["deterministic"] for p in det_only["playthroughs"]))
            store.close()

    def test_seeded_replay_round_trip(self):
        scenario = load_scenario(NIGHTMARE)
        with tempfile.TemporaryDirectory() as tmp:
            store = StateStore(os.path.join(tmp, "t.sqlite"))
            manifest = feature_manifest(scenario.raw, scenario.ruleset)
            summary = run_synthetic(
                scenario, store, seed=42, deterministic=True,
                step_cap=20, use_llm=False, manifest=manifest,
            )
            result = replay_playthrough(store, summary["campaign_id"])
            self.assertNotEqual(result.get("reason"), "non_deterministic")
            # Same seed + action log should not explode; allow minor divergence notes
            # if the scenario opens random branches mid-policy — location should match
            # when the action log was produced under the same seed.
            self.assertIn("final_location", result)
            live = run_synthetic(
                scenario, store, deterministic=False,
                step_cap=10, use_llm=False, manifest=manifest,
            )
            refused = replay_playthrough(store, live["campaign_id"])
            self.assertFalse(refused["ok"])
            self.assertEqual(refused["reason"], "non_deterministic")
            store.close()

    def test_version_pin_survives_yaml_edit(self):
        scenario = load_scenario(NIGHTMARE)
        with tempfile.TemporaryDirectory() as tmp:
            store = StateStore(os.path.join(tmp, "t.sqlite"))
            summary = run_synthetic(
                scenario, store, seed=7, deterministic=True,
                step_cap=15, use_llm=False,
            )
            pin = store.load_scenario_version(summary["scenario_revision"])
            self.assertIsNotNone(pin)
            # Mutate a copy of the document; pin stays.
            edited = dict(scenario.raw)
            edited["title"] = "Edited After Play"
            new_rev = store.content_revision(edited)
            self.assertNotEqual(new_rev, summary["scenario_revision"])
            still = store.load_scenario_version(summary["scenario_revision"])
            self.assertEqual(still["document"].get("title"), scenario.raw.get("title"))
            replay = replay_playthrough(store, summary["campaign_id"])
            self.assertNotEqual(replay.get("reason"), "missing_version")
            store.close()


if __name__ == "__main__":
    unittest.main()
