"""Pack Import: heuristics, scripted PDF ops, create+commit smoke (no live Drive/LLM)."""
from __future__ import annotations

import json
import os
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from dmcore import pack_import as pi
from dmcore.author import read_document
from dmcore import systems


class TestParseFolderId(unittest.TestCase):
    def test_url_and_bare_id(self):
        self.assertEqual(
            pi.parse_folder_id(
                "https://drive.google.com/drive/folders/1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV"
            ),
            "1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV",
        )
        self.assertEqual(
            pi.parse_folder_id("1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV"),
            "1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV",
        )
        with self.assertRaises(ValueError):
            pi.parse_folder_id("")
        with self.assertRaises(ValueError):
            pi.parse_folder_id("https://example.com/x")


class TestHeuristics(unittest.TestCase):
    def test_folder_mapping(self):
        cases = [
            ("Artwork/hero.png", "asset", "art"),
            ("Maps/Castle.png", "location", "locations"),
            ("Magic Items/sword.pdf", "kit", "items"),
            ("Magic Items/loot_cleaver.jpg", "kit", "items"),
            ("SpeciesVariants/wolfkin.md", "kit", "species"),
            ("Music Puzzle/theme.ogg", "puzzle", "puzzles"),
            ("Letters/handout.txt", "fact", "facts"),
            ("armyofthedamned.pdf", "pdf", "scenario"),
        ]
        for path, action, kind in cases:
            mapped = pi.classify_path(path)
            self.assertEqual(mapped["action"], action, path)
            self.assertEqual(mapped["kind"], kind, path)

    def test_build_queue_selects_confident_rows(self):
        files = [
            {"path": "Artwork/a.png", "id": "1", "name": "a.png"},
            {"path": "notes.tmp", "id": "2", "name": "notes.tmp"},
        ]
        queue = pi.build_queue_from_listing(files, session="s1", ruleset="ember-lite")
        self.assertEqual(len(queue["rows"]), 2)
        art = queue["rows"][0]
        self.assertTrue(art["selected"])
        self.assertEqual(art["action"], "asset")


class TestScriptedOps(unittest.TestCase):
    def test_scripted_ops_validate(self):
        ops, kit = pi.scripted_ops_from_text(
            "Army of the Damned\nA cold wind.",
            ruleset="ember-lite",
            title_hint="Army of the Damned",
        )
        self.assertTrue(any(op.get("path") == "title" for op in ops if op.get("op") == "set"))
        doc = pi._minimal_document("ember-lite", "army-of-the-damned", "Army of the Damned")
        from dmcore.author import apply_scenario_ops

        checked = apply_scenario_ops(ops, document=doc, commit=False)
        self.assertTrue(checked["ok"], checked.get("issues"))
        self.assertEqual(kit.get("kinds"), [])
        self.assertEqual(kit.get("tables"), {})


class TestLocalScanAndCommit(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.pack = self.tmp / "pack"
        (self.pack / "Artwork").mkdir(parents=True)
        (self.pack / "Maps").mkdir()
        (self.pack / "Artwork" / "banner.png").write_bytes(b"\x89PNG\r\n\x1a\n")
        (self.pack / "Maps" / "keep.png").write_bytes(b"\x89PNG\r\n\x1a\n")
        (self.pack / "brief.txt").write_text("Army of the Damned\nA cold wind over Innistrad.", encoding="utf-8")
        self.scenarios = self.tmp / "scenarios"
        self.scenarios.mkdir()
        self.overlay = self.tmp / "overlays"
        self.overlay.mkdir()
        self.stage_root = self.tmp / "pack-import"
        self.stage_root.mkdir()
        self._patches = [
            mock.patch.object(pi, "staging_root", lambda: self.stage_root),
            mock.patch.object(systems, "OVERLAY_DIR", self.overlay),
        ]
        for p in self._patches:
            p.start()

    def tearDown(self):
        for p in self._patches:
            p.stop()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_scan_local_and_commit(self):
        result = pi.scan_pack(
            local_path=str(self.pack),
            ruleset="ember-lite",
            provider_name="scripted",
            download=False,
        )
        self.assertTrue(result["ok"], result)
        queue = result["queue"]
        self.assertTrue(any(r["action"] == "location" for r in queue["rows"]))
        self.assertTrue(queue.get("ops"))
        # Accept maps + art; skip noise.
        for row in queue["rows"]:
            row["selected"] = row["action"] in ("location", "asset", "pdf") or row["kind"] == "art"
        committed = pi.commit_pack(
            result["session"],
            queue=queue,
            scenarios_dir=self.scenarios,
            copy_assets=True,
        )
        self.assertTrue(committed["ok"], committed)
        path = Path(committed["path"])
        self.assertTrue(path.is_file())
        doc = read_document(str(path))
        self.assertEqual(doc["ruleset"], "ember-lite")
        self.assertTrue(doc["starting_location"])
        self.assertGreaterEqual(len(doc.get("locations") or []), 1)
        loc = next(l for l in doc["locations"] if l.get("id") == doc["starting_location"])
        art_dir = path.with_suffix("").parent / f"{path.stem}.art"
        loc_dir = path.with_suffix("").parent / f"{path.stem}.locations"
        self.assertTrue(art_dir.is_dir() or loc_dir.is_dir())
        self.assertTrue(
            (art_dir.is_dir() and any(art_dir.iterdir()))
            or (loc_dir.is_dir() and any(loc_dir.iterdir()))
        )
        # Map images should bind onto the place after commit.
        if loc_dir.is_dir() and any(loc_dir.iterdir()):
            self.assertTrue(str(loc.get("art") or ""))

    def test_drive_list_mocked(self):
        listing = [
            {
                "id": "f1",
                "name": "castle.png",
                "path": "Maps/castle.png",
                "mime": "image/png",
                "size": 12,
            }
        ]
        with mock.patch.object(pi, "list_drive_folder", return_value=listing), mock.patch.object(
            pi, "download_drive_file", side_effect=lambda fid, dest, token=None: (
                dest.parent.mkdir(parents=True, exist_ok=True),
                dest.write_bytes(b"png"),
                dest,
            )[-1],
        ):
            result = pi.scan_pack(
                folder="1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV",
                ruleset="ember-lite",
                token="fake-token",
                provider_name="scripted",
                download=True,
            )
        self.assertTrue(result["ok"])
        rows = result["queue"]["rows"]
        self.assertEqual(rows[0]["action"], "location")


class TestCreateScenarioFile(unittest.TestCase):
    def test_writes_unique_yaml(self):
        tmp = Path(tempfile.mkdtemp())
        try:
            a = pi.create_scenario_file(
                scenario_id="pack-smoke",
                title="Pack Smoke",
                ruleset="ember-lite",
                scenarios_dir=tmp,
            )
            b = pi.create_scenario_file(
                scenario_id="pack-smoke",
                title="Pack Smoke",
                ruleset="ember-lite",
                scenarios_dir=tmp,
            )
            self.assertNotEqual(a.name, b.name)
            doc = read_document(str(a))
            self.assertEqual(doc["id"], a.stem)
            self.assertEqual(doc["starting_location"], "start")
            self.assertEqual(doc["party"], [{"id": "pc", "name": "Adventurer", "kind": "pc"}])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_dicebound_blank_create_reloads_with_hp_sanity_and_dice(self):
        from dmcore.content_import import import_scenario

        tmp = Path(tempfile.mkdtemp())
        try:
            path = pi.create_scenario_file(
                scenario_id="blank-investigator",
                title="Blank Investigator",
                ruleset="dicebound",
                scenarios_dir=tmp,
            )
            imported = import_scenario(path.read_text(encoding="utf-8"))
            self.assertTrue(imported["ok"], imported)
            sheet = imported["document"]["party"][0]
            self.assertEqual(sheet["hp"], 12)
            self.assertEqual(sheet["sanity"], 13)
            self.assertEqual(len(sheet["dice"]), 4)
            self.assertEqual(sheet["dice"][0]["id"], "iron")
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_renamed_ruleset_keeps_the_same_authored_starter_party(self):
        from dmcore.content_import import import_scenario

        tmp = Path(tempfile.mkdtemp())
        rulesets = tmp / "rulesets"
        scenarios = tmp / "scenarios"
        rulesets.mkdir()
        starter = systems.profile_for("dicebound")["starter_party"]
        (rulesets / "veil-copy.json").write_text(
            json.dumps({"id": "veil-copy", "starter_party": starter}),
            encoding="utf-8",
        )
        try:
            path = pi.create_scenario_file(
                scenario_id="renamed-blank",
                title="Renamed Blank",
                ruleset="veil-copy",
                scenarios_dir=scenarios,
                rulesets_dir=rulesets,
            )
            imported = import_scenario(path.read_text(encoding="utf-8"))
            self.assertTrue(imported["ok"], imported)
            sheet = imported["document"]["party"][0]
            self.assertEqual(sheet["hp"], 12)
            self.assertEqual(sheet["sanity"], 13)
            self.assertEqual(sheet["dice"], starter[0]["dice"])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_packaged_ruleset_layout_keeps_the_authored_starter_party(self):
        from fnmatch import fnmatch

        from dmcore.content_import import _core, import_scenario

        repo = Path(__file__).resolve().parents[2]
        engine = repo / "engine"
        allowlist = repo / "packaging" / "content-allowlist.txt"
        patterns = [
            line.strip()
            for line in allowlist.read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        ]
        tmp = Path(tempfile.mkdtemp())
        packaged = tmp / "engine"
        rulesets = packaged / "rulesets"
        scenarios = packaged / "scenarios"
        rulesets.mkdir(parents=True)
        scenarios.mkdir()
        try:
            for path in sorted((engine / "rulesets").rglob("*")):
                if not path.is_file() or path.name.startswith("."):
                    continue
                rel = path.relative_to(engine).as_posix()
                if any(
                    fnmatch(rel, pattern) or fnmatch(rel, pattern.replace("/**", "/*"))
                    for pattern in patterns
                ):
                    target = packaged / rel
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(path, target)
            self.assertTrue(
                (rulesets / "dicebound.json").is_file(),
                "packaged Studio must ship the rulebook the table plays from",
            )
            self.assertTrue(
                (rulesets / "starters" / "dicebound.json").is_file(),
                "packaged Studio must ship the authored starter party",
            )
            path = pi.create_scenario_file(
                scenario_id="packaged-blank",
                title="Packaged Blank",
                ruleset="dicebound",
                scenarios_dir=scenarios,
                rulesets_dir=rulesets,
            )
            imported = import_scenario(path.read_text(encoding="utf-8"))
            self.assertTrue(imported["ok"], imported)
            sheet = imported["document"]["party"][0]
            self.assertEqual(sheet["hp"], 12)
            self.assertEqual(sheet["sanity"], 13)
            self.assertEqual(len(sheet["dice"]), 4)
            self.assertEqual(sheet["dice"][0]["id"], "iron")

            pack = tmp / "pack"
            pack.mkdir()
            (pack / "brief.txt").write_text("Lantern Ferry\nA cold wind.", encoding="utf-8")
            staging = tmp / "pack-import"
            staging.mkdir()
            scanned = json.loads(
                _core("scan_pack")(
                    json.dumps(
                        {
                            "staging_root": str(staging),
                            "local_path": str(pack),
                            "ruleset": "dicebound",
                            "provider": "scripted",
                            "rulesets_dir": str(rulesets),
                        }
                    )
                )
            )
            self.assertTrue(scanned["ok"], scanned)
            committed = json.loads(
                _core("commit_pack")(
                    json.dumps(
                        {
                            "staging_root": str(staging),
                            "scenarios_dir": str(scenarios),
                            "rulesets_dir": str(rulesets),
                            "session": scanned["session"],
                            "queue": scanned["queue"],
                        }
                    )
                )
            )
            self.assertTrue(committed["ok"], committed)
            committed_doc = import_scenario(
                Path(committed["path"]).read_text(encoding="utf-8")
            )
            self.assertTrue(committed_doc["ok"], committed_doc)
            committed_sheet = committed_doc["document"]["party"][0]
            self.assertEqual(committed_sheet["hp"], 12)
            self.assertEqual(committed_sheet["sanity"], 13)
            self.assertEqual(len(committed_sheet["dice"]), 4)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


class TestRemapAndHeuristics(unittest.TestCase):
    def test_remap_and_cycle(self):
        row = {"action": "asset", "kind": "art", "selected": True, "slug": "x", "label": "X"}
        remapped = pi.remap_row(row, action="location", kind="locations")
        self.assertEqual(remapped["action"], "location")
        self.assertEqual(remapped["kind"], "locations")
        cycled = pi.cycle_remap(remapped)
        self.assertNotEqual((cycled["action"], cycled["kind"]), ("location", "locations"))

    def test_single_pdf_lists_as_one_file(self):
        tmp = Path(tempfile.mkdtemp())
        try:
            pdf = tmp / "one-shot.pdf"
            pdf.write_bytes(b"%PDF-1.4\n")
            files = pi.list_local_folder(pdf)
            self.assertEqual(len(files), 1)
            self.assertEqual(files[0]["name"], "one-shot.pdf")
            mapped = pi.classify_path(files[0]["path"])
            self.assertEqual(mapped["action"], "pdf")
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_heuristic_scaffold_before_llm(self):
        queue = {
            "ruleset": "ember-lite",
            "title": "Fog Keep",
            "rows": [
                {
                    "id": "r1",
                    "action": "location",
                    "kind": "locations",
                    "slug": "keep",
                    "label": "Keep",
                    "source": "Maps/Keep.png",
                    "selected": True,
                },
                {
                    "id": "r2",
                    "action": "fact",
                    "kind": "facts",
                    "slug": "letter",
                    "label": "Letter",
                    "source": "Letters/letter.txt",
                    "selected": True,
                },
                {
                    "id": "r3",
                    "action": "puzzle",
                    "kind": "puzzles",
                    "slug": "music",
                    "label": "Music",
                    "source": "Music Puzzle/theme.png",
                    "selected": True,
                },
            ],
        }
        ops, kit = pi.heuristic_ops_from_queue(queue, title_hint="Fog Keep")
        self.assertTrue(any(op.get("path") == "starting_location" for op in ops if op.get("op") == "set"))
        self.assertTrue(any(op.get("id") == "keep" for op in ops if op.get("collection") == "locations"))
        self.assertTrue(any(op.get("id") == "letter" for op in ops if op.get("collection") == "facts"))
        self.assertTrue(any(op.get("id") == "solve-music" for op in ops if op.get("collection") == "objectives"))
        self.assertIn("puzzles", (kit.get("tables") or {}))


def _solid_png(path: Path, size: int = 420, rgb: tuple[int, int, int] = (180, 90, 40)) -> None:
    """Write a solid RGB PNG large enough for pack-import image extraction."""
    import struct
    import zlib

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = b"".join(b"\x00" + bytes(rgb) * size for _ in range(size))
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


# Original adventure. DDEX1-9 cannot be redistributed, so the tests build this
# PDF instead of reading a machine-local download.
_ADVENTURE_BODY = """
Lantern Ferry

A short original adventure used as a redistributable pack-import fixture.

Part 1: Gate Riot
The square fills with shouting dock workers.

1. Plaza Steps
Reed Scouts attack from the steps. Combat starts at once.

2. Wagon Yard
A Thorn Bear breaks its chain and attacks the yard.

3. Bell Tower
A quiet stair. Make a DC 12 Wisdom (Perception) check.

Part 2: River Dock
The characters reach the ferry slips.

4. North Slip
Dock Guards attack anyone who boards without a token.

5. Rope Loft
Coils of wet rope. A DC 15 Dexterity check frees a skiff.

6. Chart Room
Maps of the channel cover one wall.

Part 3: Mill Island
The mill sits on a stone pier.

7. Grind Hall
Mara Voss watches the stones and attacks if the hall wakes.

8. Grain Bin
Sacks of grain hide a narrow crawl.

9. Kiln Shed
Ash Crows attack from the rafters.

Part 4: Beacon Cliff
The last stretch is a cliff road.

10. Switchback
Marsh Wolves attack along the narrow road.

11. Beacon Stair
Lantern Cultists attack at the landing.

12. Signal Platform
The fire basket is cold. A DC 11 Constitution saving throw.

Encounter 1. Shock Party
A small group of Ferry Hands assaults the characters.

Treasure Awards
Item Name  GP Value
Voss tent  125
Scout cache  50

Faction Assignment (Harbor Watch): Securing the ferry satisfies this assignment.
Faction Assignment (Mill Compact): Taking Mara Voss alive satisfies this assignment.
"""

_ADVENTURE_CREATURES = (
    (
        "Reed Scout",
        "Medium humanoid (any), any alignment",
        "12 (leather armor)",
        "11 (2d8 + 2)",
        "1/8 (25 XP)",
        "Shortsword. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.",
        "Hit: 4 (1d6 + 1) slashing damage.",
    ),
    (
        "Thorn Bear",
        "Large beast, unaligned",
        "13 (natural armor)",
        "59 (7d10 + 21)",
        "3 (700 XP)",
        "Claw. Melee Weapon Attack: +7 to hit, reach 5 ft., one target.",
        "Hit: 10 (1d10 + 5) slashing damage.",
    ),
    (
        "Mara Voss, Warden",
        "Medium humanoid, lawful neutral",
        "15 (scale mail)",
        "32 (5d8 + 10)",
        "2 (450 XP)",
        "Longsword. Melee Weapon Attack: +5 to hit, reach 5 ft., one target.",
        "Hit: 8 (1d8 + 4) slashing damage.",
    ),
    (
        "Dock Guard",
        "Medium humanoid, any alignment",
        "14 (chain shirt)",
        "16 (3d8 + 3)",
        "1/4 (50 XP)",
        "Spear. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.",
        "Hit: 5 (1d6 + 2) piercing damage.",
    ),
    (
        "Ferry Hand",
        "Medium humanoid, any alignment",
        "11 (padded)",
        "9 (2d8)",
        "1/8 (25 XP)",
        "Club. Melee Weapon Attack: +2 to hit, reach 5 ft., one target.",
        "Hit: 2 (1d4) bludgeoning damage.",
    ),
    (
        "Marsh Wolf",
        "Medium beast, unaligned",
        "13 (natural armor)",
        "11 (2d8 + 2)",
        "1/4 (50 XP)",
        "Bite. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.",
        "Hit: 7 (2d4 + 2) piercing damage.",
    ),
    (
        "Lantern Cultist",
        "Medium humanoid, chaotic neutral",
        "12 (leather armor)",
        "22 (5d8)",
        "1 (200 XP)",
        "Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.",
        "Hit: 4 (1d4 + 2) piercing damage.",
    ),
    (
        "River Snake",
        "Small beast, unaligned",
        "13 (natural armor)",
        "2 (1d6 - 1)",
        "1/8 (25 XP)",
        "Bite. Melee Weapon Attack: +5 to hit, reach 5 ft., one target.",
        "Hit: 1 piercing damage.",
    ),
    (
        "Gate Porter",
        "Medium humanoid, any alignment",
        "10",
        "4 (1d8)",
        "0 (10 XP)",
        "Fist. Melee Weapon Attack: +2 to hit, reach 5 ft., one target.",
        "Hit: 2 bludgeoning damage.",
    ),
    (
        "Ash Crow",
        "Small beast, unaligned",
        "12",
        "1 (1d4 - 1)",
        "0 (10 XP)",
        "Beak. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.",
        "Hit: 1 piercing damage.",
    ),
    (
        "Mill Hand",
        "Medium humanoid, any alignment",
        "10",
        "4 (1d8)",
        "0 (10 XP)",
        "Staff. Melee Weapon Attack: +2 to hit, reach 5 ft., one target.",
        "Hit: 3 (1d6) bludgeoning damage.",
    ),
)

_HANDOUT_LABELS = (
    "Map 1: North Gate",
    "Map 2: River Dock",
    "Map 3: Mill Island",
    "Player Handout 1",
    "Player Handout 2",
)


def write_redistributable_adventure_pdf(path: Path) -> None:
    """Write an original adventure PDF the pack-import tests can open in CI."""
    import fitz

    lines = _ADVENTURE_BODY.strip().splitlines()
    lines.append("")
    lines.append("Appendix 1: Monster/NPC Statistics")
    for name, size, ac, hp, cr, attack, hit in _ADVENTURE_CREATURES:
        lines.extend([
            "",
            name,
            size,
            f"Armor Class {ac}",
            f"Hit Points {hp}",
            "Speed 30 ft.",
            f"Challenge {cr}",
            "Actions",
            attack,
            hit,
        ])
    png = path.with_suffix(".png")
    _solid_png(png)
    doc = fitz.open()
    try:
        page = doc.new_page(width=612, height=792)
        y = 72.0
        for line in lines:
            if y > 760:
                page = doc.new_page(width=612, height=792)
                y = 72.0
            if line:
                page.insert_text((54, y), line, fontsize=10, fontname="helv")
            y += 13
        for label in _HANDOUT_LABELS:
            page = doc.new_page(width=612, height=792)
            page.insert_text((54, 64), label, fontsize=16, fontname="helv")
            page.insert_image(fitz.Rect(72, 100, 492, 520), filename=str(png))
        path.parent.mkdir(parents=True, exist_ok=True)
        doc.save(str(path))
    finally:
        doc.close()
        png.unlink(missing_ok=True)


class TestAppendixStatBlocks(unittest.TestCase):
    SAMPLE = """
Appendix 1:
Monster/NPC
Statistics
Bandit
Medium humanoid (any race), any non-lawful alignment

Armor Class 12 (leather armor)
Hit Points 11 (2d8 + 2)
Speed 30 ft.

Senses passive Perception 10
Languages any one language (usually Common)
Challenge 1/8 (25 XP)
Actions
Scimitar. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.
Hit: 4 (1d6 + 1) slashing damage.
Light Crossbow. Ranged Weapon Attack: +3 to hit, range 80 ft./320
ft., one target. Hit: 5 (1d8 + 1) piercing damage.

Jeralla, Sorcerer
Medium humanoid (dragonborn), chaotic evil

Armor Class 13 (mage armor)
Hit Points 21 (5d6 + 5)
Speed 30 ft.

Challenge 2 (450 XP)

Actions
Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 4 (1d4 + 2) piercing damage.

Player Handout 1

Map 1: Grimshackle Jail
"""

    def test_parse_enemies_and_named_npc(self):
        blocks = pi.parse_5e_stat_blocks(self.SAMPLE)
        names = {b["name"] for b in blocks}
        self.assertIn("Bandit", names)
        self.assertIn("Jeralla, Sorcerer", names)
        bandit = next(b for b in blocks if b["name"] == "Bandit")
        self.assertEqual(bandit["hp"], 11)
        self.assertEqual(bandit["ac"], 12)
        self.assertEqual(bandit["to_hit"], 3)
        self.assertIn("1d6", bandit["damage"])
        self.assertGreaterEqual(len(bandit["attack_table"]), 2)
        jeralla = next(b for b in blocks if b["name"].startswith("Jeralla"))
        self.assertTrue(jeralla.get("npc"))
        self.assertEqual(jeralla["tier"], "elite")

    def test_kit_from_pdf_text(self):
        kit = pi.kit_from_pdf_text(self.SAMPLE)
        self.assertIn("bandit", kit["enemies"])
        self.assertEqual(kit["enemies"]["bandit"]["ac"], 12)
        self.assertIn("jeralla-sorcerer", kit["npcs"])
        markers = pi.parse_pdf_handout_markers(self.SAMPLE)
        labels = {m["name"] for m in markers}
        self.assertIn("Player Handout 1", labels)
        self.assertTrue(any(m["name"].startswith("Map 1") for m in markers))

    def test_redistributable_pdf_stat_blocks(self):
        folder = Path(tempfile.mkdtemp())
        pdf = folder / "lantern-ferry.pdf"
        try:
            write_redistributable_adventure_pdf(pdf)
            text = pi.extract_pdf_text(pdf)
            kit = pi.kit_from_pdf_text(text)
            enemies = kit.get("enemies") or {}
            self.assertGreaterEqual(len(enemies), 10, sorted(enemies))
            self.assertIn("reed-scout", enemies)
            self.assertIn("thorn-bear", enemies)
            self.assertEqual(enemies["reed-scout"]["hp"], 11)
            self.assertEqual(enemies["reed-scout"]["ac"], 12)
            self.assertTrue(enemies["reed-scout"]["attack_table"])
            # Named characters land as both enemy cards and NPC stubs.
            self.assertTrue(
                any("mara" in k for k in enemies) or any("mara" in k for k in (kit.get("npcs") or {})),
                sorted(enemies),
            )
        finally:
            shutil.rmtree(folder, ignore_errors=True)


class TestAreasOnlyHarvest(unittest.TestCase):
    SAMPLE = """
Death House

Areas of the House

1. Entrance
A cold foyer. Wolves howl outside. Combat may erupt if the pack enters.

2. Main Hall
A grand staircase rises into darkness. Make a DC 12 Wisdom (Perception) check.

3. Den of Wolves
Three wolves lurk here waiting to attack.

4. Kitchen and Pantry
Rusty knives and spoiled meat.

5. Dining Room
A long table set for a feast that never came.

Appendix 1:
Monster/NPC
Statistics
Wolf
Medium beast, unaligned
Armor Class 13
Hit Points 11 (2d8 + 2)
Challenge 1/4 (50 XP)
Actions
Bite. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 7 (2d4 + 2) piercing damage.
"""

    def test_numbered_rooms_without_parts(self):
        kit = pi.kit_from_pdf_text(self.SAMPLE)
        harvest = pi.harvest_adventure_body(
            self.SAMPLE,
            enemies=kit.get("enemies") or {},
            title_hint="Death House",
        )
        areas = [loc for loc in harvest["locations"] if loc.get("kind") == "area"]
        self.assertGreaterEqual(len(areas), 5, [a["name"] for a in areas])
        self.assertTrue(harvest.get("starting_location"))
        self.assertNotIn(harvest["starting_location"], (pi.STUB_START, pi.STUB_HUB))


class TestChooseYourPathHarvest(unittest.TestCase):
    SAMPLE = """
About the Adventure
The Castle of Madness is an introductory solo adventure for Dungeons & Dragons 5E.

#1
A freezing morning. Wolves howl in the distance.
 If you head toward the castle, go to 2.
 If you seek shelter, go to 3.

#2
You reach the icy gates. Make a DC 12 Strength check.
 If you succeed, go to 4.
 If you fail, go to 3.

#3
A cave offers warmth. An ice fiend waits inside!
 Draw your weapon and attack! Go to 4.

#4
The final chamber. You have survived the Castle of Madness.
"""

    def test_cyoa_sections_become_places(self):
        enemies = {
            "ice-fiend": {
                "id": "ice-fiend",
                "name": "Ice Fiend",
                "hp": 28,
                "ac": 15,
                "to_hit": 4,
                "damage": "1d6",
            }
        }
        harvest = pi.harvest_choose_your_path(self.SAMPLE, enemies=enemies)
        ids = {loc["id"] for loc in harvest["locations"]}
        self.assertEqual(ids, {"section-1", "section-2", "section-3", "section-4"})
        self.assertEqual(harvest["starting_location"], "section-1")
        one = next(loc for loc in harvest["locations"] if loc["id"] == "section-1")
        self.assertIn("section-2", one["exits"])
        self.assertIn("section-3", one["exits"])
        wired = [e for e in harvest["encounters"] if e.get("enemies")]
        self.assertTrue(wired, harvest["encounters"])
        self.assertTrue(any(op.get("path") == "starting_location" for op in pi.body_harvest_to_ops(harvest) if op.get("op") == "set"))


class TestBodyHarvest(unittest.TestCase):
    SAMPLE = """
Outlaws of the Test Route

Part 1: Riot in Phlan
Podol Plaza erupts as citizens protest.

Caravan Looters
A small group of five commoners break away from the mob.
Players wishing to avoid a fight can attempt a DC 15 Charisma check (Persuasion).

Part 2: Grimshackle Jail
The characters travel to a private prison.

The Outlaw Prisoner
Picking the lock requires a successful DC 15 Dexterity check.

Part 3: Kings Pyre
The rest of the adventure takes place at the ruined statue.

1. Dead Cleric
A dead cleric of Helm is lashed to a tree.
Kobolds watch from the brush.

2. Kobold Camp
Jeralla keeps an owlbear chained here. Combat is likely if the camp wakes.

Poisonous Toadstools
A patch of striped toadstools grows near the back of the cave.
Any creature ingesting them must succeed on a DC 11 Constitution saving throw.

Part 4: Orc Assault
The cult sends an orc war band.

Encounter 1. Orc Shock Troops
A small group of orcs assaults the characters.

Treasure Awards
Item Name   GP Value
Sahnd Krulek’s tent   125
Kobold treasure (area 4)  50

Faction Assignment (Harpers): Capturing the spy Sharrak satisfies this assignment.
Faction Assignment (Zhentarim): Capturing Krulek alive satisfies this assignment.

Appendix 1:
Monster/NPC
Statistics
Bandit
Medium humanoid (any race), any non-lawful alignment
Armor Class 12 (leather armor)
Hit Points 11 (2d8 + 2)
Challenge 1/8 (25 XP)
Actions
Scimitar. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.
Hit: 4 (1d6 + 1) slashing damage.

Commoner
Medium humanoid (any race), any alignment
Armor Class 10
Hit Points 4 (1d8)
Challenge 0 (10 XP)
Actions
Club. Melee Weapon Attack: +2 to hit, reach 5 ft., one target.
Hit: 2 (1d4) bludgeoning damage.

Orc
Medium humanoid (orc), chaotic evil
Armor Class 13 (hide armor)
Hit Points 15 (2d8 + 6)
Challenge 1/2 (100 XP)
Actions
Greataxe. Melee Weapon Attack: +5 to hit, reach 5 ft., one target.
Hit: 9 (1d12 + 3) slashing damage.

Owlbear
Large monstrosity, unaligned
Armor Class 13 (natural armor)
Hit Points 59 (7d10 + 21)
Challenge 3 (700 XP)
Actions
Beak. Melee Weapon Attack: +7 to hit, reach 5 ft., one creature.
Hit: 10 (1d10 + 5) piercing damage.

Jeralla, Sorcerer
Medium humanoid (dragonborn), chaotic evil
Armor Class 13 (mage armor)
Hit Points 21 (5d6 + 5)
Challenge 2 (450 XP)
Actions
Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 4 (1d4 + 2) piercing damage.
"""

    def test_fixture_parts_areas_features_objectives(self):
        kit = pi.kit_from_pdf_text(self.SAMPLE)
        harvest = pi.harvest_adventure_body(self.SAMPLE, enemies=kit.get("enemies") or {})
        parts = [loc for loc in harvest["locations"] if loc.get("kind") == "part"]
        areas = [loc for loc in harvest["locations"] if loc.get("kind") == "area"]
        self.assertEqual(len(parts), 4, [p["name"] for p in parts])
        self.assertGreaterEqual(len(areas), 2, [a["name"] for a in areas])
        self.assertTrue(harvest.get("starting_location"))
        self.assertNotIn(harvest["starting_location"], (pi.STUB_START, pi.STUB_HUB))
        # Features include a DC check and the poisonous toadstools hazard.
        all_features = [f for loc in harvest["locations"] for f in (loc.get("features") or [])]
        self.assertTrue(any("DC 15" in f.get("name", "") for f in all_features), all_features)
        self.assertTrue(any("toadstool" in f.get("name", "").lower() for f in all_features), all_features)
        wired = [e for e in harvest["encounters"] if e.get("enemies")]
        self.assertGreaterEqual(len(wired), 1, harvest["encounters"])
        self.assertTrue(any(e.get("enemies") for e in wired))
        self.assertGreaterEqual(len(harvest["objectives"]), 2, harvest["objectives"])
        self.assertTrue(harvest.get("items"), harvest.get("items"))
        ops = pi.body_harvest_to_ops(harvest)
        self.assertTrue(any(op.get("id") == pi.STUB_START and op.get("op") == "remove" for op in ops))
        self.assertTrue(any(op.get("collection") == "locations" and op.get("op") == "upsert" for op in ops))
        self.assertTrue(any(op.get("collection") == "encounters" for op in ops))
        self.assertTrue(any(op.get("collection") == "objectives" for op in ops))

    def test_redistributable_pdf_body_completeness(self):
        pdf_dir = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, pdf_dir, ignore_errors=True)
        pdf = pdf_dir / "lantern-ferry.pdf"
        write_redistributable_adventure_pdf(pdf)
        text = pi.extract_pdf_text(pdf)
        kit = pi.kit_from_pdf_text(text)
        harvest = pi.harvest_adventure_body(text, enemies=kit.get("enemies") or {})
        parts = [loc for loc in harvest["locations"] if loc.get("kind") == "part"]
        areas = [loc for loc in harvest["locations"] if loc.get("kind") == "area"]
        self.assertGreaterEqual(len(parts), 4, [p["name"] for p in parts])
        self.assertGreaterEqual(len(areas), 10, [a["name"] for a in areas])
        wired = [e for e in harvest["encounters"] if e.get("enemies")]
        self.assertGreaterEqual(len(wired), 1, harvest["encounters"])
        self.assertTrue(
            any(
                (foe.get("template_id") in (kit.get("enemies") or ""))
                or (foe.get("name") or "").lower() in {
                    str(v.get("name") or "").split(",", 1)[0].lower()
                    for v in (kit.get("enemies") or {}).values()
                }
                for e in wired
                for foe in (e.get("enemies") or [])
            ),
            wired[:3],
        )
        self.assertGreaterEqual(len(harvest["objectives"]), 1, harvest["objectives"])
        # Full scan should validate and extract handout/map images.
        stage_root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, stage_root, ignore_errors=True)
        scenarios = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, scenarios, ignore_errors=True)
        try:
            with mock.patch.object(pi, "staging_root", lambda: stage_root):
                result = pi.scan_pack(
                    local_path=str(pdf),
                    ruleset="ember-lite",
                    provider_name="scripted",
                    download=False,
                )
            self.assertTrue(result["ok"], result)
            queue = result["queue"]
            self.assertTrue(queue.get("validation_ok"), queue.get("validation_issues"))
            issues = " ".join(queue.get("ai_issues") or [])
            self.assertIn("body harvest", issues)
            self.assertIn("pdf images", issues)
            image_rows = [
                row for row in queue.get("rows") or []
                if str(row.get("local") or "").endswith(".png")
            ]
            self.assertGreaterEqual(len(image_rows), 5, [r.get("label") for r in image_rows])
            loc_ids = {
                op.get("id")
                for op in queue.get("ops") or []
                if op.get("op") == "upsert" and op.get("collection") == "locations"
            }
            self.assertNotIn(pi.STUB_START, loc_ids)
            self.assertNotIn(pi.STUB_HUB, loc_ids)
            self.assertGreaterEqual(len(loc_ids), 14, sorted(loc_ids)[:20])
            with mock.patch.object(pi, "staging_root", lambda: stage_root), mock.patch.object(
                systems, "OVERLAY_DIR", scenarios / "overlays"
            ):
                (scenarios / "overlays").mkdir(parents=True, exist_ok=True)
                committed = pi.commit_pack(
                    result["session"],
                    queue=queue,
                    scenarios_dir=scenarios,
                    copy_assets=True,
                )
            self.assertTrue(committed.get("ok"), committed)
            doc = read_document(committed["path"])
            self.assertGreaterEqual(len(doc.get("locations") or []), 14)
            self.assertNotEqual(doc.get("starting_location"), pi.STUB_START)
            self.assertTrue(doc.get("encounters") or doc.get("objectives"))
            stem_path = Path(committed["path"]).with_suffix("")
            parent = stem_path.parent
            stem = Path(committed["path"]).stem
            loc_dir = parent / f"{stem}.locations"
            art_dir = parent / f"{stem}.art"
            docs_dir = parent / f"{stem}.docs"
            art_present = any(
                folder.is_dir() and any(folder.iterdir())
                for folder in (loc_dir, art_dir, docs_dir)
            )
            self.assertTrue(art_present, "expected handout/map images on shelves")
        finally:
            shutil.rmtree(stage_root, ignore_errors=True)
            shutil.rmtree(scenarios, ignore_errors=True)
            shutil.rmtree(pdf_dir, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()


def test_prune_staging_drops_committed_and_stale_sessions(tmp_path, monkeypatch):
    import os
    import time

    from dmcore import pack_import

    monkeypatch.setenv("DM_DATA", str(tmp_path))
    root = pack_import.staging_root()
    for name in ("fresh", "done", "old"):
        (root / name).mkdir()
        (root / name / "queue.json").write_text("{}")
    (root / "done" / "committed").touch()
    long_ago = time.time() - pack_import.STALE_STAGING_SECONDS - 60
    for path in (root / "old", root / "old" / "queue.json"):
        os.utime(path, (long_ago, long_ago))

    assert sorted(pack_import.prune_staging()) == ["done", "old"]
    assert [p.name for p in root.iterdir()] == ["fresh"]
