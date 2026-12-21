"""P1A-09. A Studio document, the Rust ruleset, and the installed host plan.

The saved document is ``authoring_v2``. The Rust compiler lowers it to the
procedure plan the host installs. Reopening that document and that campaign
keeps the same identities and the same play. ``import_checks`` stays the
procedure-only importer and is not this path.
"""

import json
import tempfile
import unittest
from pathlib import Path

from dmcore import core_bridge
from dmcore.contract import publish
from dmcore.runtime import Archive, Host


def installed_core():
    import enedi_core

    installed = Path(enedi_core.__file__).resolve()
    if "site-packages" not in installed.as_posix():
        raise AssertionError(f"enedi_core is not the installed wheel: {installed}")
    return enedi_core


def studio_book():
    return {
        "id": "lamp",
        "name": "Lamp",
        "family": "blank",
        "sheet": "written",
        "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
        "kit": {"items": {"lamp": {
            "id": "lamp", "name": "Lamp", "light": 2,
            "plays": [{
                "name": "Shine",
                "cost": {"resource": "light", "amount": 1},
                "effect": {
                    "operation": "move", "target": "ally",
                    "amount": 1, "parameters": {},
                },
            }],
        }}},
        "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
        "rules": {"target": 11},
        "procedures": {
            "version": 1,
            "revision": "compare",
            "resources": [{
                "id": "light", "label": "Light", "min": 0, "max": 6,
                "initial": 1, "owner": "personal",
            }],
            "procedures": [{
                "id": "search", "label": "Search", "player_action": True,
                "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}],
            }],
        },
        "layout": {
            "player": {"play": ["actions"]},
            "gm": {"scene": ["actions"]},
        },
        "book": {"advice": [{"id": "bell", "rule": "search", "text": "Sound it."}]},
    }


def save_document(directory):
    """Editor path: compile the Studio book, then save the authoring document."""
    bundle = core_bridge.compile_bundle(studio_book())
    if not bundle["ok"]:
        raise AssertionError(bundle["diagnostics"])
    document = bundle["draft"]
    path = Path(directory) / "lamp.authoring.json"
    path.write_text(json.dumps(document), encoding="utf-8")
    return path, document


def load_document(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def assert_stable(document, ruleset, plan):
    rules = document["rules"]
    if ruleset["format"] != "authoring_v2" or ruleset["rules"] != rules:
        raise AssertionError("the Rust ruleset changed the saved document")
    presents = plan["presents"]
    if presents["owners"] != rules["owners"]:
        raise AssertionError("owners changed")
    if presents["actions"] != rules["actions"]:
        raise AssertionError("actions changed")
    if presents["seats"] != rules["seats"]:
        raise AssertionError("seats changed")
    if presents["book_links"] != rules["book_links"]:
        raise AssertionError("book links changed")
    if presents["book_entries"] != rules["book_entries"]:
        raise AssertionError("book entries changed")
    hosted = {row["id"]: row["initial"] for row in plan["resources"]}
    for row in rules["resources"]:
        ident = f"{row['owner']}.{row['id']}"
        if hosted.get(ident) != row["initial"]:
            raise AssertionError(f"resource {ident} changed")
    for row in rules["fields"]:
        ident = f"{row['owner']}.{row['id']}"
        if hosted.get(ident) != row["initial"]["number"]:
            raise AssertionError(f"field {ident} changed")
    procedures = {row["id"] for row in plan["procedures"]}
    if procedures != {row["id"] for row in rules["procedures"]}:
        raise AssertionError("procedures changed")
    values = {row["id"]: row["initial"] for row in plan["values"]}
    for row in rules["values"]:
        ident = f"{row['owner']}.{row['id']}"
        if values.get(ident) != row["initial"]["number"]:
            raise AssertionError(f"value {ident} changed")
    return hosted


def play_search(plan, archive, campaign_id, command_id):
    published = publish(plan, ruleset_id="lamp")
    host = Host(archive, published, campaign_id=campaign_id)
    if host.executor != "rust":
        raise AssertionError(f"the installed host is pinned to {host.executor}")
    result = host.command({
        "command_id": command_id,
        "kind": "start",
        "procedure": "search",
        "seat": "ada",
    })
    session = host.archive.session(campaign_id)["session"]
    return host, published, result, session


def balance(session, resource, owner="shared"):
    key = json.dumps([owner, resource])
    values = session["values"]
    if key not in values:
        raise AssertionError(f"{resource} missing from {values}")
    return values[key]


class AuthoringRoundTrip(unittest.TestCase):
    def open_archive(self, path):
        # unittest runs cleanups in reverse order. Release SQLite before the
        # temporary directory is removed, including on an assertion failure.
        archive = Archive(path)
        self.addCleanup(archive.conn.close)
        return archive

    def test_the_document_ruleset_and_host_plan_keep_one_play(self):
        """P1A-09. Identities survive the round trip, and search spends the same light."""
        installed_core()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path, saved = save_document(directory.name)
        opened = load_document(path)
        compiled = core_bridge.compile_authoring(opened)
        lowered = core_bridge.host_plan(opened)
        self.assertEqual(compiled["diagnostics"], [])
        self.assertTrue(lowered["ok"], lowered.get("diagnostics"))
        self.assertEqual(lowered["ruleset"], compiled["plan"])
        hosted = assert_stable(opened, compiled["plan"], lowered["plan"])
        self.assertEqual(hosted["ada.nerve"], 2)
        self.assertEqual(hosted["lamp.light"], 2)
        self.assertEqual(hosted["fog.severity"], 1)
        self.assertEqual(hosted["actor.light"], 1)
        resource = next(r for r in lowered["plan"]["resources"] if r["id"] == "actor.light")
        self.assertEqual(resource["owner"], "personal")
        self.assertEqual(saved, opened)

        archive = self.open_archive(str(Path(directory.name) / "campaign.sqlite"))
        host, _published, result, session = play_search(
            lowered["plan"], archive, "lamp", "search-1",
        )
        self.assertEqual(result["status"], "completed")
        self.assertEqual(balance(session, "actor.light", owner="ada"), 0)
        self.assertNotIn(json.dumps(["shared", "actor.light"]), session["values"])
        self.assertEqual(balance(session, "ada.nerve"), 2)
        self.assertEqual(balance(session, "lamp.light"), 2)
        self.assertEqual(balance(session, "fog.severity"), 1)
        stored = host.archive.plan_document(host.published["digest"])
        self.assertEqual(stored["presents"]["book_links"], opened["rules"]["book_links"])

        unknown = core_bridge.host_plan({**opened, "format": "authoring_v1"})
        self.assertIsNone(unknown["plan"])
        self.assertEqual(unknown["diagnostics"][0]["code"], "UNKNOWN_FORMAT")
        self.assertEqual(
            unknown["diagnostics"][0]["message"],
            'unknown format "authoring_v1"; expected authoring_v2',
        )
        missing = dict(opened)
        missing.pop("format")
        refused = core_bridge.host_plan(missing)
        self.assertIsNone(refused["plan"])
        self.assertEqual(
            refused["diagnostics"][0]["message"],
            "missing format; expected authoring_v2",
        )

        imported = core_bridge.import_checks(studio_book())
        self.assertEqual(imported["scope"], "procedures_only")
        self.assertEqual(imported["draft"]["rules"]["fields"], [])
        self.assertEqual(imported["draft"]["rules"]["book_links"], [])
        self.assertNotIn("ada", [row["id"] for row in imported["draft"]["rules"]["owners"]])
        self.assertIn("ada.nerve", hosted)

    def test_reopening_the_document_and_the_campaign_keeps_the_play(self):
        """P1A-09. The saved document and the installed campaign play search the same way."""
        installed_core()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path, _saved = save_document(directory.name)
        opened = load_document(path)
        lowered = core_bridge.host_plan(opened)
        self.assertTrue(lowered["ok"], lowered.get("diagnostics"))
        archive_path = str(Path(directory.name) / "campaign.sqlite")
        archive = self.open_archive(archive_path)
        host, published, result, session = play_search(
            lowered["plan"], archive, "lamp", "search-1",
        )
        self.assertEqual(result["status"], "completed")
        spent = balance(session, "actor.light", owner="ada")
        self.assertEqual(spent, 0)
        digest = published["digest"]
        stored_links = host.archive.plan_document(digest)["presents"]["book_links"]
        archive.conn.close()

        reopened = load_document(path)
        again = core_bridge.host_plan(reopened)
        self.assertTrue(again["ok"], again.get("diagnostics"))
        assert_stable(reopened, again["ruleset"], again["plan"])
        fresh = self.open_archive(str(Path(directory.name) / "fresh.sqlite"))
        _host, _published, replayed, fresh_session = play_search(
            again["plan"], fresh, "lamp", "search-again",
        )
        self.assertEqual(replayed["status"], "completed")
        self.assertEqual(balance(fresh_session, "actor.light", owner="ada"), spent)
        self.assertEqual(balance(fresh_session, "ada.nerve"), 2)

        restored = self.open_archive(archive_path)
        installed = json.loads(
            restored.conn.execute(
                "SELECT document FROM procedure_plans WHERE digest = ?", (digest,),
            ).fetchone()["document"]
        )
        self.assertEqual(installed["presents"]["book_links"], stored_links)
        self.assertEqual(installed["presents"]["owners"], reopened["rules"]["owners"])
        self.assertEqual(
            {row["id"] for row in installed["procedures"]},
            {row["id"] for row in reopened["rules"]["procedures"]},
        )
        campaign = Host(restored, publish(again["plan"], ruleset_id="lamp"), campaign_id="lamp")
        repeated = campaign.command({
            "command_id": "search-1",
            "kind": "start",
            "procedure": "search",
            "seat": "ada",
        })
        self.assertEqual(repeated["status"], "completed")
        self.assertEqual(balance(campaign.archive.session("lamp")["session"], "actor.light", owner="ada"), spent)
