"""Section 02. The host publishes a catalogue, a plan, and the records around them."""

import tempfile
import unittest
from pathlib import Path

from dmcore.contract import (
    PlanStore,
    PROPOSED,
    World,
    catalogue,
    catalogue_digest,
    code_for,
    compile_document,
    digest_of,
    duplicate_definition,
    executable_document,
    aggregate,
    halve_of_sum,
    halve_then_add,
    select_values,
    make_definition,
    make_instance,
    make_type,
    make_zone,
    edit_draft,
    load_recovery,
    lost_copies,
    migrate,
    open_draft,
    operation,
    publish,
    save_recovery,
    rename_definition,
    sample_v1,
    seat_bindings,
    scenario_record,
)
from dmcore.procedures import OPS, ProcedureError, Runner, construct, document, run


def _play(steps, choices=None, force=None, outputs=None, **parts):
    doc = document([construct("play", "Play", steps, outputs=outputs)], revision="fixture", **parts)
    published = publish(doc, ruleset_id="fixture")
    store = PlanStore()
    pin = store.pin(published, campaign_id="camp")
    return store.resolve(pin, "play", {}, choices=choices or [], force=force or {})


class TestCatalogue(unittest.TestCase):
    def test_every_runner_operation_has_one_descriptor(self):
        rows = catalogue()
        self.assertEqual([row["op"] for row in rows], list(OPS))
        self.assertEqual(len(rows), len({row["op"] for row in rows}))
        digest = catalogue_digest()
        self.assertEqual(digest, catalogue_digest())
        self.assertEqual(len(digest), 64)

    def test_each_descriptor_names_a_real_evaluator_and_a_control(self):
        controls = {"roll", "reference", "number", "choice", "switch", "zone", "text", "list"}
        for row in catalogue():
            self.assertTrue(hasattr(Runner, row["evaluator"]), row["op"])
            self.assertEqual(row["evaluator"], "_op_" + row["op"])
            self.assertTrue(row["label"])
            self.assertTrue(row["group"])
            self.assertIn(row["control"], controls)
            self.assertTrue(row["explanation"].strip())
            self.assertIsInstance(row["can_suspend"], bool)
            self.assertIsInstance(row["deterministic"], bool)
            self.assertEqual(row["version"], 1)
            self.assertIn("UNKNOWN_FIELD", row["errors"])
            for key, field in row["inputs"].items():
                self.assertIn("type", field)
                self.assertIn("control", field, key)

    def test_only_choice_and_wait_can_suspend(self):
        suspended = {row["op"] for row in catalogue() if row["can_suspend"]}
        self.assertEqual(suspended, {"choice", "wait"})

    def test_a_proposed_operation_is_not_publishable(self):
        for op in PROPOSED:
            self.assertNotIn(op, OPS)
            with self.assertRaises(ProcedureError):
                operation(op)
        with self.assertRaises(ProcedureError):
            operation("script")

    def test_an_unknown_field_is_the_catalogues_error(self):
        for row in catalogue():
            step = {"op": row["op"], "nope": True}
            doc = document([construct("play", "Play", [step])], revision="bad")
            compiled = compile_document(doc)
            self.assertFalse(compiled["ok"], row["op"])
            codes = {item["code"] for item in compiled["diagnostics"]}
            self.assertIn("UNKNOWN_FIELD", codes)
            self.assertTrue(codes <= set(row["errors"]) | {"INVALID", "UNKNOWN_FIELD"})

    def test_a_missing_reference_and_a_type_mismatch_keep_their_codes(self):
        missing = document([construct(
            "play", "Play",
            [{"op": "set", "name": "x", "type": "number", "value": {"ref": "missing"}}],
            outputs=[{"name": "x", "type": "number"}],
        )], revision="bad")
        codes = {row["code"] for row in compile_document(missing)["diagnostics"]}
        self.assertIn("MISSING_REFERENCE", codes)

        mismatch = document([construct(
            "play", "Play",
            [{"op": "set", "name": "who", "type": "entity", "value": {"lit": "ada", "type": "entity"}},
             {"op": "compare", "as": "margin", "left": {"ref": "who"}, "right": {"lit": 1}}],
        )], revision="bad")
        codes = {row["code"] for row in compile_document(mismatch)["diagnostics"]}
        self.assertIn("TYPE_MISMATCH", codes)
        self.assertEqual(code_for({"message": "unknown operation"}), "UNKNOWN_OPERATION")


class TestPublication(unittest.TestCase):
    def test_a_label_and_a_revision_do_not_change_the_calculation(self):
        original = sample_v1()
        renamed = sample_v1()
        renamed["procedures"][0]["label"] = "Read the pair aloud"
        renamed["revision"] = "sample-2"
        renamed["presents"] = {"title": "Sample"}
        first = compile_document(original)
        second = compile_document(renamed)
        self.assertTrue(first["ok"])
        self.assertEqual(first["digest"], second["digest"])
        self.assertNotEqual(first["plan"]["revision"], second["plan"]["revision"])

        edited = sample_v1()
        edited["procedures"][1]["steps"][0]["value"]["of"][1] = {"ref": "input.left"}
        self.assertNotEqual(compile_document(edited)["digest"], first["digest"])

    def test_key_order_does_not_change_the_digest(self):
        doc = sample_v1()
        reversed_doc = {key: doc[key] for key in reversed(list(doc))}
        self.assertEqual(compile_document(doc)["digest"], compile_document(reversed_doc)["digest"])
        self.assertEqual(digest_of(executable_document(doc)), digest_of(executable_document(reversed_doc)))

    def test_a_draft_keeps_its_diagnostics_and_cannot_publish(self):
        broken = document([construct("play", "Play", [])], revision="draft-1")
        draft = open_draft(broken, draft_id="d1", base_revision="")
        self.assertEqual(draft["record"], "draft")
        self.assertTrue(draft["diagnostics"])
        self.assertNotIn("digest", draft)
        with self.assertRaises(ProcedureError) as raised:
            publish(broken, ruleset_id="draft")
        self.assertTrue(raised.exception.diagnostics)

    def test_publishing_twice_keeps_the_first_plan(self):
        store = PlanStore()
        first = publish(sample_v1(), ruleset_id="sample")
        revised = sample_v1()
        revised["revision"] = "sample-2"
        revised["procedures"][0]["label"] = "Renamed"
        second = publish(revised, ruleset_id="sample")
        self.assertEqual(first["digest"], second["digest"])
        store.add(first)
        store.add(second)
        self.assertEqual(store.plans[first["digest"]]["revision"], "sample-1")
        first["plan"]["document"]["procedures"][0]["steps"][0]["sides"] = 6
        self.assertEqual(store.plans[first["digest"]]["document"]["procedures"][0]["steps"][0]["sides"], 20)

    def test_a_campaign_runs_the_pinned_plan_and_refuses_another_digest(self):
        store = PlanStore()
        published = publish(sample_v1(), ruleset_id="sample")
        pin = store.pin(published, campaign_id="camp")
        self.assertEqual(pin["record"], "campaign")
        self.assertEqual(pin["ruleset"], "sample")
        pair = store.resolve(pin, "pair", {}, force={"dice": [8, 15]})
        self.assertEqual(pair["status"], "completed")
        self.assertEqual(pair["outputs"]["high"], 15)
        self.assertEqual(pair["outputs"]["sum"], 23)
        gap = store.resolve(pin, "gap", {"left": 23, "right": 15})
        self.assertEqual(gap["outputs"]["difference"], 8)
        self.assertEqual(gap["spent"], 0)
        paths = [row["path"] for row in published["plan"]["source"]]
        self.assertIn("procedures.pair.steps.0", paths)
        self.assertEqual(published["plan"]["source"][0]["op"], "roll")
        self.assertEqual(published["plan"]["source"][0]["version"], 1)
        with self.assertRaises(ProcedureError) as raised:
            store.resolve({**pin, "digest": "0" * 64}, "gap", {"left": 1, "right": 1})
        self.assertEqual(str(raised.exception), "PLAN_UNAVAILABLE")

    def test_a_scenario_binding_has_its_own_digest(self):
        ruleset = publish(sample_v1(), ruleset_id="sample")["digest"]
        hush = scenario_record("ta-01", ruleset_digest=ruleset, bindings={"hush": {"value": -2, "again": True}})
        ripple = scenario_record("ta-04", ruleset_digest=ruleset, bindings={"hush": {"value": 0, "again": False}})
        self.assertEqual(hush["ruleset"], ripple["ruleset"])
        self.assertNotEqual(hush["digest"], ripple["digest"])
        self.assertEqual(hush["record"], "scenario")

    def test_version_two_lowers_onto_the_same_plan_and_ignores_presentation(self):
        base = sample_v1()
        published = {
            "version": 2,
            "id": "sample",
            "revision": "sample-1",
            "catalogue": catalogue_digest(),
            "capabilities": ["roll", "set"],
            "runtime": "procedure",
            "definitions": {},
            "behaviour": {"procedures": base["procedures"]},
            "entry": {"start": "pair", "actions": ["pair", "gap"], "resume": "continue"},
            "presentation": {"labels": {"pair": "Spelled differently"}},
        }
        compiled = compile_document(published)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        self.assertEqual(compiled["digest"], compile_document(base)["digest"])
        spelled = dict(published)
        spelled["presentation"] = {"labels": {"pair": "Another spelling"}}
        self.assertEqual(compile_document(spelled)["digest"], compiled["digest"])

        broken = dict(published)
        broken["capabilities"] = ["roll", "set", "contribute"]
        self.assertFalse(compile_document(broken)["ok"])
        self.assertTrue(any(row["code"] == "UNKNOWN_OPERATION" for row in compile_document(broken)["diagnostics"]))

        stale = dict(published)
        stale["catalogue"] = "0" * 64
        self.assertTrue(any(row["code"] == "PLAN_UNAVAILABLE" for row in compile_document(stale)["diagnostics"]))

        extra = dict(published)
        extra["script"] = "print(1)"
        self.assertTrue(any(row["code"] == "UNKNOWN_FIELD" for row in compile_document(extra)["diagnostics"]))

        lost = dict(published)
        lost["entry"] = {"start": "missing", "resume": "continue"}
        self.assertTrue(any(row["code"] == "MISSING_REFERENCE" for row in compile_document(lost)["diagnostics"]))

    def test_an_incomplete_draft_recovers_from_its_own_file(self):
        whole = sample_v1()
        draft = open_draft(whole, draft_id="bell", base_revision=whole["revision"])
        self.assertEqual(draft["record"], "draft")
        self.assertEqual(draft["sequence"], 0)
        self.assertEqual(draft["unresolved"], [])
        broken = document([{
            "id": "half",
            "label": "Half a check",
            "steps": [{"op": "roll"}],
        }], revision="draft-1")
        edited = edit_draft(draft, broken)
        self.assertEqual(edited["sequence"], 1)
        self.assertTrue(edited["diagnostics"])
        self.assertTrue(edited["unresolved"])
        with self.assertRaises(ProcedureError):
            publish(broken, ruleset_id="bell")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(save_recovery(edited, directory))
            self.assertEqual(path.name, "bell.recovery.json")
            loaded = load_recovery(directory, "bell")
            self.assertEqual(loaded["sequence"], 1)
            self.assertEqual(loaded["document"]["procedures"][0]["id"], "half")
            self.assertEqual(loaded["base_revision"], whole["revision"])
            with self.assertRaises(ProcedureError):
                load_recovery(directory, "other")

    def test_a_copied_literal_without_its_source_does_not_publish(self):
        body = sample_v1()
        body["resources"] = [{"id": "light", "label": "Light", "min": 0, "max": 3, "initial": 1, "owner": "personal"}]
        kept = document(body["procedures"], revision=body["revision"], resources=body["resources"])
        step = kept["procedures"][1]["steps"][0]
        step["value"] = {"lit": 1, "copied_from": "resource.light"}
        self.assertEqual(lost_copies(kept), [])
        self.assertTrue(compile_document(kept)["ok"])
        step["value"] = {"lit": 1, "copied_from": "resource.gone"}
        compiled = compile_document(kept)
        self.assertFalse(compiled["ok"])
        self.assertTrue(any(row["code"] == "COPIED_LITERAL" for row in compiled["diagnostics"]))

    def test_a_pinned_operation_version_must_match_this_host(self):
        body = sample_v1()
        body["procedures"][0]["steps"][0]["version"] = 1
        compiled = compile_document(body)
        self.assertTrue(compiled["ok"], compiled.get("diagnostics"))
        self.assertIn({"op": "roll", "version": 1}, compiled["plan"]["operations"])
        body["procedures"][0]["steps"][0]["version"] = 2
        refused = compile_document(body)
        self.assertFalse(refused["ok"])
        self.assertTrue(any(row["code"] == "PLAN_UNAVAILABLE" for row in refused["diagnostics"]))

        published = publish(sample_v1(), ruleset_id="sample")
        store = PlanStore()
        pin = store.pin(published, campaign_id="table")
        plan = store.plans[pin["digest"]]
        plan["operations"] = [
            {**row, "version": 9} if row["op"] == "roll" else row
            for row in plan["operations"]
        ]
        with self.assertRaises(ProcedureError) as raised:
            store.resolve(pin, "pair", {}, force={"dice": [1, 1]})
        self.assertEqual(str(raised.exception), "PLAN_UNAVAILABLE")


class TestMigration(unittest.TestCase):
    def test_a_migration_is_a_new_draft_until_the_author_answers(self):
        original = document([construct(
            "play", "Play",
            [{"op": "choice", "as": "answer", "type": "boolean", "options": [{"id": "yes", "value": True}]}],
            cost=[{"resource": "actions", "amount": 1}],
        )], revision="live", resources=[{"id": "actions", "min": 0, "max": 2, "initial": 2}])
        opened = migrate(original)
        self.assertEqual(opened["draft"]["revision"], "live-draft")
        self.assertEqual(original["revision"], "live")
        self.assertFalse(original["procedures"][0]["steps"][0].get("visibility"))
        codes = {row["code"] for row in opened["questions"]}
        self.assertEqual(codes, {"AMBIGUOUS_OWNER", "AMBIGUOUS_COST", "AMBIGUOUS_VISIBILITY"})
        self.assertFalse(opened["publish"])
        answered = migrate(original, {
            "resources.actions": "personal",
            "procedures.play.cost": "open",
            "procedures.play.steps.0.visibility": "owner",
        })
        self.assertTrue(answered["publish"])
        self.assertEqual(answered["questions"], [])
        self.assertEqual(answered["draft"]["resources"][0]["owner"], "personal")
        self.assertEqual(answered["draft"]["procedures"][0]["steps"][0]["visibility"], "owner")
        self.assertFalse(original["resources"][0].get("owner"))
        refused = migrate(original, {
            "resources.actions": "personal",
            "procedures.play.cost": "reveal",
            "procedures.play.steps.0.visibility": "owner",
        })
        self.assertEqual(refused["questions"][0]["code"], "AMBIGUOUS_COST")
        self.assertFalse(refused["publish"])


class TestExpressions(unittest.TestCase):
    def test_halving_before_the_bonus_is_not_halving_the_sum(self):
        self.assertEqual(halve_then_add(7, 2), 5)
        self.assertEqual(halve_of_sum(7, 2), 4)

    def test_division_by_zero_and_overflow_fail_before_commit(self):
        with self.assertRaises(ProcedureError) as zero:
            run(document([construct(
                "play", "Play",
                [{"op": "set", "name": "q", "type": "number",
                  "value": {"calc": "div", "of": [{"lit": 1}, {"lit": 0}]}}],
            )], revision="div"), "play", {})
        self.assertIn("division by zero", str(zero.exception))

        with self.assertRaises(ProcedureError) as overflow:
            run(document([construct(
                "play", "Play",
                [{"op": "set", "name": "q", "type": "number",
                  "value": {"calc": "mul", "of": [{"lit": 2**62}, {"lit": 4}]}}],
            )], revision="overflow"), "play", {})
        self.assertIn("overflow", str(overflow.exception))

    def test_nearest_sends_a_tie_away_from_zero_and_a_boolean_is_not_a_number(self):
        from dmcore.procedures import _calc
        self.assertEqual(_calc("div", [5, 2], "nearest"), 3)
        self.assertEqual(_calc("div", [-5, 2], "nearest"), -3)
        self.assertEqual(_calc("div", [-7, 2], "zero"), -3)
        self.assertEqual(_calc("div", [-7, 2], "floor"), -4)
        with self.assertRaises(ProcedureError) as refused:
            _calc("add", [True, 1], "floor")
        self.assertIn("boolean", str(refused.exception))

    def test_selection_sorts_by_the_key_then_the_instance_and_an_empty_set_is_a_path(self):
        rows = [
            {"id": "b", "owner": "mara", "zone": "hand", "order": 2, "tags": ["focus"],
             "location": {"place": "listening"}, "icons": ["focus"], "points": 2},
            {"id": "a", "owner": "mara", "zone": "hand", "order": 2, "tags": ["focus"],
             "location": {"place": "listening"}, "icons": ["focus", "focus"], "points": 1},
            {"id": "c", "owner": "ivo", "zone": "hand", "order": 1, "tags": ["travel"],
             "location": {"place": "hall"}, "icons": [], "points": 4},
        ]
        picked = select_values(rows, owner="mara", zone="hand", place="listening", tag="focus", key="order")
        self.assertEqual([row["id"] for row in picked["taken"]], ["a", "b"])
        self.assertIsNone(picked["empty"])
        self.assertEqual(select_values(rows, owner="ada", empty="pass")["empty"], "pass")
        asked = select_values(rows, owner="mara", take="ask")
        self.assertEqual(asked["ask"], ["a", "b"])
        self.assertEqual(select_values(rows, take="random", chooser=lambda count: count - 1)["taken"][0]["id"], "c")
        self.assertEqual(aggregate([], "count")["value"], 0)
        self.assertEqual(aggregate([], "sum", field="points")["value"], 0)
        self.assertEqual(aggregate(rows, "sum", field="points")["value"], 7)
        self.assertEqual(aggregate(rows, "distinct", field="owner")["value"], 2)
        self.assertEqual(aggregate(rows, "symbols", symbol="focus")["value"], 3)
        self.assertEqual(aggregate(rows, "min", field="points")["value"], 1)
        with self.assertRaises(ProcedureError) as empty:
            aggregate([], "max", field="points")
        self.assertIn("fallback", str(empty.exception))
        self.assertEqual(aggregate([], "max", field="points", fallback=0)["value"], 0)


class TestIdentity(unittest.TestCase):
    def test_rename_keeps_the_id_and_duplicate_rewrites_only_owned_ids(self):
        card = make_type("card", [{"name": "face", "type": "text"}])
        prism = make_definition(
            "prism", card["id"], label="Prism",
            fields={"family": "dice", "binds": "focus"},
            abilities=[{"id": "focus", "amends": "focus"}],
        )
        renamed = rename_definition(prism, "The Prism")
        self.assertEqual(renamed["id"], "prism")
        self.assertEqual(renamed["label"], "The Prism")
        self.assertEqual(prism["label"], "Prism")

        copy_of = duplicate_definition(prism)
        self.assertEqual(copy_of["id"], "prism-copy")
        self.assertEqual(copy_of["abilities"][0]["id"], "focus-copy")
        self.assertEqual(copy_of["abilities"][0]["amends"], "focus-copy")
        self.assertEqual(copy_of["fields"]["binds"], "focus-copy")
        self.assertEqual(copy_of["fields"]["family"], "dice")
        self.assertEqual(prism["id"], "prism")

    def test_two_instances_keep_their_own_owners_and_one_primary_zone(self):
        world = World()
        world.add_type(make_type("card", []))
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        world.add_instance(make_instance("c1", "notebook", owner="ivo", controller="ivo"))
        world.add_zone(make_zone("hand-a", owner="mara", kinds=["card"], capacity=2))
        world.add_zone(make_zone("hand-b", owner="ivo", kinds=["card"], capacity=1))
        world.add_zone(make_zone("play", owner="table", kinds=["card"], capacity=1))
        world.place("n1", "hand-a")
        world.place("c1", "hand-b")
        self.assertEqual(world.instances["n1"]["owner"], "mara")
        self.assertEqual(world.instances["c1"]["owner"], "ivo")
        self.assertEqual(world.instances["n1"]["zone"], "hand-a")
        world.place("n1", "play")
        self.assertEqual(world.zones["hand-a"]["members"], [])
        self.assertEqual(world.zones["play"]["members"], ["n1"])
        with self.assertRaises(ProcedureError) as full:
            world.place("c1", "play")
        self.assertEqual(str(full.exception), "ZONE_FULL")
        self.assertEqual(world.instances["c1"]["zone"], "hand-b")
        world.add_zone(make_zone("supply", owner="table", kinds=["token"]))
        with self.assertRaises(ProcedureError) as kind:
            world.place("n1", "supply")
        self.assertEqual(str(kind.exception), "WRONG_KIND")

    def test_retiring_a_definition_leaves_the_instance_and_containment_cannot_cycle(self):
        world = World()
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        world.retire_definition("notebook")
        self.assertNotIn("notebook", world.definitions)
        self.assertEqual(world.instances["n1"]["definition"], "notebook")
        world.relate("room", "table", "contains")
        world.relate("table", "drawer", "contains")
        with self.assertRaises(ProcedureError) as cycle:
            world.relate("drawer", "room", "contains")
        self.assertEqual(str(cycle.exception), "CONTAINMENT_CYCLE")
        self.assertEqual(len(world.relations), 2)

    def test_two_copies_keep_uses_place_and_effects_through_a_save(self):
        world = World()
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        listening = {"ref": "location", "place": "listening"}
        hall = {"ref": "location", "place": "hall"}
        world.add_instance(make_instance(
            "n1", "notebook", owner="mara", uses=2, location=listening, effects=["ready"],
        ))
        world.add_instance(make_instance(
            "c1", "notebook", owner="ivo", controller="ivo", uses=0, location=hall, effects=[],
        ))
        world.name_place("listening", "Listening Room")
        loaded = World.load(world.save())
        world.name_place("listening", "The Archive")
        self.assertEqual(loaded.instances["n1"]["owner"], "mara")
        self.assertEqual(loaded.instances["n1"]["uses"], 2)
        self.assertEqual(loaded.instances["n1"]["location"], listening)
        self.assertEqual(loaded.instances["n1"]["effects"], ["ready"])
        self.assertEqual(loaded.instances["c1"]["owner"], "ivo")
        self.assertEqual(loaded.instances["c1"]["uses"], 0)
        self.assertEqual(loaded.instances["c1"]["location"], hall)
        self.assertEqual(loaded.instances["c1"]["effects"], [])
        self.assertEqual(loaded.places["listening"], "Listening Room")
        self.assertEqual(world.instances["n1"]["location"]["place"], "listening")

    def test_leaving_play_releases_both_slots_and_returns_the_marker(self):
        world = World()
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        world.add_definition(make_definition("seal", "marker", label="Seal"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        world.add_instance(make_instance("seal-1", "seal", owner="table"))
        world.add_zone(make_zone("play", owner="table", kinds=["card", "marker"], capacity=4))
        world.add_zone(make_zone("supply", owner="table", kinds=["marker"], capacity=2))
        world.place("n1", "play")
        world.place("seal-1", "play")
        world.relate("n1", "hand", "occupies")
        world.relate("n1", "off", "occupies")
        world.relate("n1", "seal-1", "attached", policy="return", to="supply")
        world.leave_play("n1")
        self.assertIsNone(world.instances["n1"]["zone"])
        self.assertEqual(world.zones["play"]["members"], [])
        self.assertEqual(world.zones["supply"]["members"], ["seal-1"])
        self.assertEqual([row["role"] for row in world.relations], [])

    def test_a_marker_without_a_policy_leaves_the_card_in_play(self):
        world = World()
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        world.add_definition(make_definition("seal", "marker", label="Seal"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        world.add_instance(make_instance("seal-1", "seal", owner="table"))
        world.add_zone(make_zone("play", owner="table", kinds=["card", "marker"]))
        world.place("n1", "play")
        world.relate("n1", "hand", "occupies")
        world.relate("n1", "seal-1", "attached")
        with self.assertRaises(ProcedureError) as refused:
            world.leave_play("n1")
        self.assertEqual(str(refused.exception), "MARKER_POLICY")
        self.assertEqual(world.instances["n1"]["zone"], "play")
        self.assertEqual(world.zones["play"]["members"], ["n1"])
        self.assertEqual(len(world.relations), 2)

    def test_a_new_controller_keeps_the_inventory(self):
        world = World()
        world.add_definition(make_definition("archivist", "character", label="Archivist"))
        world.add_definition(make_definition("notebook", "card", label="Notebook"))
        world.add_instance(make_instance("mara", "archivist", owner="mara", controller="mara"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        world.add_zone(make_zone("hand-a", owner="mara", kinds=["card"]))
        world.place("n1", "hand-a")
        world.set_controller("mara", "ivo")
        self.assertEqual(world.instances["mara"]["controller"], "ivo")
        self.assertEqual(world.instances["mara"]["owner"], "mara")
        self.assertEqual(world.inventory("mara"), ["mara", "n1"])
        self.assertEqual(world.instances["n1"]["zone"], "hand-a")
        bound = seat_bindings(
            actor="mara", source="n1", owner="mara", controller="ivo", target="noise", seat="mara",
        )
        self.assertEqual(bound["owner"], "mara")
        self.assertEqual(bound["controller"], "ivo")
        self.assertEqual(bound["seat"], "mara")
        self.assertEqual(bound["actor"], "mara")

    def test_delete_lists_the_links_and_a_pinned_definition_keeps_its_fields(self):
        world = World()
        world.add_definition(make_definition("notebook", "card", label="Notebook", fields={"face": "paper"}))
        world.add_definition(make_definition("journal", "card", label="Journal"))
        world.add_instance(make_instance("n1", "notebook", owner="mara"))
        self.assertEqual(world.incoming("notebook"), ["n1"])
        with self.assertRaises(ProcedureError) as blocked:
            world.author_delete("notebook")
        self.assertEqual(str(blocked.exception), "UNRESOLVED_REFERENCE")
        self.assertIn("notebook", world.definitions)
        self.assertEqual(world.instances["n1"]["definition"], "notebook")
        world.author_delete("notebook", replacement="journal")
        self.assertEqual(world.instances["n1"]["definition"], "journal")
        self.assertNotIn("notebook", world.definitions)
        world.pin_definition("journal")
        world.rename("journal", "The Journal")
        self.assertEqual(world.definitions["journal"]["label"], "The Journal")
        self.assertEqual(world.definitions["journal"]["id"], "journal")
        with self.assertRaises(ProcedureError) as pinned:
            world.write_fields("journal", {"face": "vellum"})
        self.assertEqual(str(pinned.exception), "PINNED_DEFINITION")
        self.assertEqual(world.definitions["journal"]["fields"], {})
        world.add_definition(make_definition("chart", "card", label="Chart"))
        world.add_instance(make_instance("c1", "chart", owner="ivo"))
        world.retire_definition("chart")
        self.assertEqual(world.instances["c1"]["definition"], "chart")
        with self.assertRaises(ProcedureError):
            world.publish_check()


class TestEveryOperation(unittest.TestCase):
    """Each published operation runs through a pinned plan."""

    def test_dice_values_and_composition(self):
        roll = _play([
            {"op": "roll", "as": "blow", "count": {"lit": 2}, "sides": 6},
            {"op": "read", "roll": "blow", "reading": "sum", "as": "total"},
            {"op": "set", "name": "high", "type": "number", "value": {"read": "blow", "reading": "highest"}},
            {"op": "compare", "as": "margin", "left": {"ref": "high"}, "right": {"lit": 1}},
            {"op": "reroll", "roll": "blow", "count": 1, "sides": 6},
        ], force={"blow": [4, 2], "blow.reroll": [6]})
        self.assertEqual(roll["status"], "completed")
        self.assertEqual(roll["captures"]["blow"]["original"], [4, 2])

        paid = _play(
            [{"op": "adjust", "resource": "hope", "amount": {"lit": -1}}, {"op": "commit"}],
            resources=[{"id": "hope", "min": 0, "max": 3, "initial": 3, "owner": "personal"}],
        )
        self.assertEqual(paid["values"]['["table", "hope"]'], 2)
        self.assertTrue(all(row["committed"] for row in paid["mutations"]))

        refunded = _play(
            [{"op": "adjust", "resource": "hope", "amount": {"lit": -1}},
             {"op": "cancel", "refund": ["staged"], "stop": True}],
            resources=[{"id": "hope", "min": 0, "max": 3, "initial": 3, "owner": "personal"}],
        )
        self.assertEqual(refunded["status"], "cancelled")
        self.assertEqual(refunded["values"]['["table", "hope"]'], 3)

        branched = _play([
            {"op": "branch", "when": {"lit": True, "type": "boolean"}, "then": [
                {"op": "set", "name": "taken", "type": "number", "value": {"lit": 1}},
            ]},
            {"op": "repeat", "max": 2, "steps": [
                {"op": "set", "name": "taken", "type": "number", "value": {"lit": 2}},
            ]},
        ])
        self.assertEqual(branched["status"], "completed")

        called = document([
            construct("play", "Play", [{"op": "call", "procedure": "next", "max_depth": 2}]),
            construct("next", "Next", [{"op": "set", "name": "done", "type": "boolean",
                                        "value": {"lit": True, "type": "boolean"}}],
                      outputs=[{"name": "done", "type": "boolean"}]),
        ], revision="call")
        self.assertEqual(_through(called)["status"], "completed")

    def test_decisions_effects_and_progress(self):
        chosen = _play(
            [{"op": "choice", "as": "pick", "type": "number",
              "options": [{"id": "one", "value": 1}, {"id": "two", "value": 2}]}],
            choices=[{"option": "one"}],
            outputs=[{"name": "pick", "type": "number"}],
        )
        self.assertEqual(chosen["status"], "completed")
        self.assertEqual(chosen["outputs"]["pick"], 1)

        waited = _play(
            [{"op": "wait", "kind": "reaction", "optional": True},
             {"op": "set", "name": "after", "type": "boolean", "value": {"lit": True, "type": "boolean"}}],
            choices=[{"reaction": "pass"}],
        )
        self.assertEqual(waited["status"], "completed")

        marked = _play([
            {"op": "condition", "id": "prone"},
            {"op": "effect", "id": "ward", "listen": "adjust", "resource": "hope", "add": 1, "priority": 1},
            {"op": "emit", "event": "marked", "for": "table"},
            {"op": "target", "who": "self", "as": "actor"},
            {"op": "advance", "track": "noise", "amount": {"lit": 1}},
            {"op": "unlock", "ability": "focus"},
            {"op": "end", "outcome": "passed"},
        ], tracks=[{"id": "noise", "min": 0, "max": 6, "initial": 0}])
        self.assertEqual(marked["ended"], "passed")
        self.assertEqual(marked["conditions"][0]["id"], "prone")
        self.assertTrue(any(event["id"] == "marked" for event in marked["events"]))
        self.assertEqual(marked["values"]['["track", "noise"]'], 1)
        self.assertIn("focus", marked["unlocked"]["table"])

    def test_cards_and_tokens(self):
        drawn = _play(
            [{"op": "draw", "from": "draw", "to": "hand", "count": 1, "as": "taken"},
             {"op": "shuffle", "zone": "discard", "into": "draw"},
             {"op": "move", "card": "spark", "from": "hand", "to": "play"},
             {"op": "reveal", "card": "spark"},
             {"op": "search", "zone": "play", "card": "spark", "as": "found"},
             {"op": "exchange", "left": "spark", "right": "bolt"},
             {"op": "exhaust", "card": {"id": "spark"}},
             {"op": "ready", "card": "spark"}],
            zones=[
                {"id": "draw", "initial": []},
                {"id": "hand", "initial": ["spark"]},
                {"id": "play", "initial": []},
                {"id": "discard", "initial": ["bolt", "ash"]},
            ],
        )
        # Draw finds an empty draw pile, shuffle moves the discard, and the
        # hand's spark still moves. Exchange then swaps spark with bolt.
        self.assertTrue(any(event["id"] == "empty_supply" for event in drawn["events"]))
        self.assertIn("bolt", drawn["zones"]["play"])
        self.assertTrue(any(event["id"] == "card_revealed" for event in drawn["events"]))

        missed = _play(
            [{"op": "move", "card": "missing", "from": "hand", "to": "play"}],
            zones=[{"id": "hand", "initial": []}, {"id": "play", "initial": []}],
        )
        self.assertTrue(any(event["id"] == "invalid_target" for event in missed["events"]))

        tokens = _play(
            [{"op": "token_draw", "from": "bag", "as": "pulled", "reveal": True},
             {"op": "token_face", "token": {"ref": "pulled"}, "face": "ripple"},
             {"op": "token_transfer", "token": {"ref": "pulled"}, "to": "ivo"},
             {"op": "token_return", "token": {"ref": "pulled"}, "to": "bag"}],
            zones=[{"id": "bag", "initial": [{"id": "h1", "face": "hush"}]}],
        )
        self.assertEqual(tokens["status"], "completed")
        self.assertEqual(tokens["zones"]["bag"][0]["face"], "ripple")
        self.assertEqual(tokens["zones"]["bag"][0]["owner"], "ivo")

        empty = _play(
            [{"op": "token_draw", "from": "bag", "as": "pulled"}],
            zones=[{"id": "bag", "initial": []}],
        )
        self.assertTrue(any(event["id"] == "empty_supply" for event in empty["events"]))

    def test_every_operation_appears_in_a_pinned_source_map(self):
        covered = set()
        for name, steps, parts in _fixtures():
            doc = document([construct("play", "Play", steps)], revision=name, **parts)
            if name == "call":
                doc = document([
                    construct("play", "Play", steps),
                    construct("next", "Next", [{"op": "set", "name": "done", "type": "boolean",
                                                "value": {"lit": True, "type": "boolean"}}]),
                ], revision="call")
            published = publish(doc, ruleset_id=name)
            covered.update(row["op"] for row in published["plan"]["source"])
            result = PlanStore()
            pin = result.pin(published, campaign_id=name)
            ran = result.resolve(pin, "play", {}, choices=_choices(name), force=_force(name))
            self.assertIn(ran["status"], ("completed", "cancelled"), name)
        self.assertEqual(covered, set(OPS))


def _through(doc):
    published = publish(doc, ruleset_id="fixture")
    store = PlanStore()
    return store.resolve(store.pin(published, campaign_id="camp"), "play", {})


def _choices(name):
    if name == "choice":
        return [{"option": "one"}]
    if name == "wait":
        return [{"reaction": "pass"}]
    return []


def _force(name):
    if name == "roll":
        return {"blow": [4, 2], "blow.reroll": [6]}
    return {}


def _fixtures():
    hope = [{"id": "hope", "min": 0, "max": 3, "initial": 3, "owner": "personal"}]
    cards = [
        {"id": "draw", "initial": ["spark"]},
        {"id": "hand", "initial": []},
        {"id": "play", "initial": ["bolt"]},
        {"id": "discard", "initial": ["ash"]},
    ]
    bag = [{"id": "bag", "initial": [{"id": "h1", "face": "hush"}]}]
    dice = [{"id": "shell", "cap": 1, "faces": [{}, {"Tide": 1}]}]
    return [
        ("face", [{"op": "face", "die": "shell", "index": 0, "attribute": "Tide", "resource": "gleam"}],
         {"dice": dice, "resources": [{"id": "gleam", "min": 0, "max": 3, "initial": 0, "owner": "personal"}]}),
        ("pool", [{"op": "pool"}], {"dice": dice}),
        ("react", [{"op": "react", "blow": "wave", "attribute": "Tide", "cost": 1, "defence": 2}],
         {"dice": dice, "pools": {"Tide": 1}, "blows": [{"id": "wave", "face": 1, "ac": 1, "to_hit": 0}]}),
        ("strike", [{"op": "strike", "attribute": "Tide", "damage": 1, "ac": 10}], {"pool": {"Tide": 1}}),
        ("roll", [{"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 6}], {}),
        ("read", [{"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 6},
                  {"op": "read", "roll": "blow", "reading": "sum", "as": "total"}], {}),
        ("reroll", [{"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 6},
                    {"op": "reroll", "roll": "blow", "count": 1, "sides": 6}], {}),
        ("compare", [{"op": "set", "name": "n", "type": "number", "value": {"lit": 2}},
                     {"op": "compare", "as": "margin", "left": {"ref": "n"}, "right": {"lit": 1}}], {}),
        ("set", [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}], {}),
        ("adjust", [{"op": "adjust", "resource": "hope", "amount": {"lit": -1}}], {"resources": hope}),
        ("condition", [{"op": "condition", "id": "prone"}], {}),
        ("effect", [{"op": "effect", "id": "ward", "listen": "adjust", "add": 1}], {}),
        ("emit", [{"op": "emit", "event": "marked", "for": "table"}], {}),
        ("choice", [{"op": "choice", "as": "pick", "type": "number",
                     "options": [{"id": "one", "value": 1}]}], {}),
        ("wait", [{"op": "wait", "kind": "reaction", "optional": True}], {}),
        ("target", [{"op": "target", "who": "self", "as": "actor"}], {}),
        ("call", [{"op": "call", "procedure": "next", "max_depth": 2}], {}),
        ("repeat", [{"op": "repeat", "max": 1, "steps": [
            {"op": "set", "name": "n", "type": "number", "value": {"lit": 1}},
        ]}], {}),
        ("branch", [{"op": "branch", "when": {"lit": True, "type": "boolean"}, "then": [
            {"op": "set", "name": "n", "type": "number", "value": {"lit": 1}},
        ]}], {}),
        ("commit", [{"op": "adjust", "resource": "hope", "amount": {"lit": -1}}, {"op": "commit"}],
         {"resources": hope}),
        ("cancel", [{"op": "adjust", "resource": "hope", "amount": {"lit": -1}},
                    {"op": "cancel", "refund": ["staged"]}], {"resources": hope}),
        ("draw", [{"op": "draw", "from": "draw", "to": "hand", "count": 1}], {"zones": cards}),
        ("shuffle", [{"op": "shuffle", "zone": "discard", "into": "draw"}], {"zones": cards}),
        ("move", [{"op": "move", "card": "spark", "from": "draw", "to": "hand"}], {"zones": cards}),
        ("place", [{"op": "place", "card": "spark", "zone": "hand", "text": "Spark"}], {"zones": cards}),
        ("amend", [{"op": "amend", "card": "spark", "text": "Spark"}], {"zones": cards}),
        ("reveal", [{"op": "reveal", "card": "spark"}], {"zones": cards}),
        ("search", [{"op": "search", "zone": "draw", "card": "spark", "as": "found"}], {"zones": cards}),
        ("exchange", [{"op": "exchange", "left": "spark", "right": "bolt"}], {"zones": cards}),
        ("exhaust", [{"op": "exhaust", "card": "spark"}],
         {"zones": [{"id": "draw", "initial": [{"id": "spark"}]}]}),
        ("ready", [{"op": "ready", "card": "spark"}],
         {"zones": [{"id": "draw", "initial": [{"id": "spark", "exhausted": True}]}]}),
        ("token_draw", [{"op": "token_draw", "from": "bag", "as": "pulled"}], {"zones": bag}),
        ("token_transfer", [{"op": "token_draw", "from": "bag", "as": "pulled"},
                            {"op": "token_transfer", "token": {"ref": "pulled"}, "to": "ivo"}], {"zones": bag}),
        ("token_face", [{"op": "token_draw", "from": "bag", "as": "pulled"},
                        {"op": "token_face", "token": {"ref": "pulled"}, "face": "ripple"}], {"zones": bag}),
        ("token_return", [{"op": "token_draw", "from": "bag", "as": "pulled"},
                          {"op": "token_return", "token": {"ref": "pulled"}, "to": "bag"}], {"zones": bag}),
        ("advance", [{"op": "advance", "track": "noise", "amount": {"lit": 1}}],
         {"tracks": [{"id": "noise", "min": 0, "max": 6, "initial": 0}]}),
        ("unlock", [{"op": "unlock", "ability": "focus"}], {}),
        ("end", [{"op": "end", "outcome": "passed"}], {}),
    ]


if __name__ == "__main__":
    unittest.main()
