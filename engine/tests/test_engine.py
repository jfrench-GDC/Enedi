"""The engine: the single source of truth.

The defining property of this slice is that **the engine validates and records
every state change, and a rejected action leaves the world unchanged.** These
tests pin that down: a transfer you can't make changes nothing; a hit deals
damage; a critical doubles it; the world is mutated only through the engine.
"""
import unittest

from dmcore.engine import (Engine, InsufficientPossessionError,
                             TargetDownError, EntityNotFoundError)
from ._util import make_campaign, FakeRoller, signature, BaseTest


class TestPossession(BaseTest):
    def test_transfer_moves_item(self):
        _, eng, _ = make_campaign()
        eng.transfer_item("pc", "halven", "ring")
        self.assertTrue(eng.has_item("halven", "ring"))
        self.assertFalse(eng.has_item("pc", "ring"))

    def test_rejected_transfer_leaves_state_unchanged(self):
        _, eng, _ = make_campaign()
        # pc does not have 'lantern' (it's a world object, not in pc's inventory)
        before = signature(eng.campaign)
        with self.assertRaises(InsufficientPossessionError):
            eng.transfer_item("pc", "halven", "lantern")
        after = signature(eng.campaign)
        self.assertEqual(before, after)  # the world did not change
        # and no stray transfer event was logged
        self.assertFalse(any(ev.type == "item_transfer" for ev in eng.campaign.event_log))

    def test_missing_entity_raises(self):
        _, eng, _ = make_campaign()
        with self.assertRaises(EntityNotFoundError):
            eng.transfer_item("pc", "nobody", "ring")


class TestCombat(BaseTest):
    def _ashward_here(self, eng):
        foe = eng._resolve("ashward")
        foe.data["location"] = eng.campaign.current_location
        return foe

    def test_attack_applies_damage_on_hit(self):
        sc, eng, _ = make_campaign()
        self._ashward_here(eng)
        # Force a reliable hit: ashward has ac 14; give the roll a 12 -> 12+2=14 hits.
        eng.roller = FakeRoller(faces=[12, 6])  # to-hit face, then damage face
        before = eng._resolve("ashward").hp
        o = eng.attack("pc", "ashward")
        self.assertTrue(o.hit)
        self.assertEqual(eng._resolve("ashward").hp, before - o.damage)

    def test_attack_critical_doubles_damage(self):
        _, eng, _ = make_campaign()
        self._ashward_here(eng)
        # natural 20 -> critical; Ashward's 1d6+2 with face 4 → 6, doubled to 12
        eng.roller = FakeRoller(faces=[20, 4])
        o = eng.attack("pc", "ashward")
        self.assertTrue(o.critical)
        self.assertEqual(o.damage, 12)
        self.assertEqual(eng._resolve("ashward").hp, 0)

    def test_attack_miss_deals_no_damage(self):
        _, eng, _ = make_campaign()
        self._ashward_here(eng)
        eng.roller = FakeRoller(faces=[1])  # natural 1 -> fumble, always misses
        before = eng._resolve("ashward").hp
        o = eng.attack("pc", "ashward")
        self.assertFalse(o.hit)
        self.assertEqual(eng._resolve("ashward").hp, before)

    def test_attacking_down_target_raises(self):
        _, eng, _ = make_campaign()
        self._ashward_here(eng)
        eng.apply_damage("ashward", 100)
        with self.assertRaises(TargetDownError):
            eng.attack("pc", "ashward")


class TestHP(BaseTest):
    def test_damage_floors_at_zero(self):
        _, eng, _ = make_campaign()
        eng.apply_damage("pc", 999)
        self.assertEqual(eng._resolve("pc").hp, 0)
        self.assertIn("down", eng._resolve("pc").conditions)

    def test_heal_caps_at_max(self):
        _, eng, _ = make_campaign()
        eng.apply_damage("pc", 5)
        eng.heal("pc", 100)
        self.assertEqual(eng._resolve("pc").hp, 12)  # max_hp


class TestChecks(BaseTest):
    def test_ability_check_uses_modifier(self):
        _, eng, _ = make_campaign()
        eng.roller = FakeRoller(faces=[10])
        # pc WIS modifier is +3; natural 10 + 3 = 13 < DC 15 -> fail
        o = eng.ability_check("pc", "WIS", 15, purpose="perceive")
        self.assertEqual(o.natural, 10)
        self.assertEqual(o.modifier, 3)
        self.assertFalse(o.success)
        # the roll was recorded with the modifier baked into the formula
        self.assertTrue(any(r.purpose == "perceive" for r in eng.campaign.roll_log))

    def test_engine_is_only_mutation_path(self):
        # Mutating the campaign object directly is possible in Python, but the
        # *engine* is the only thing that records it. We assert that a legitimate
        # sequence of engine calls produces a consistent, recorded world.
        _, eng, _ = make_campaign()
        eng.transfer_item("pc", "halven", "ring")
        eng.apply_damage("ashward", 3)
        eng.set_objective("Reach the Hollow", "in_progress")
        # everything is in the event log
        types = {ev.type for ev in eng.campaign.event_log}
        self.assertIn("item_transfer", types)
        self.assertIn("damage", types)
        self.assertIn("objective", types)


DOCK = "tests/python_games/scenarios/nightmare_dicebound.yaml"


class TestPlaceResolution(BaseTest):
    """A move must not be refused on formatting alone. The model (or a player)
    names a place loosely — ``town-square``, ``The Town Square``, ``the town
    square`` — and the engine should still find it. But an ambiguous or absent
    place must *not* guess.
    """

    def setUp(self):
        _, self.eng, _ = make_campaign(DOCK)

    def test_loose_references_resolve_to_the_same_place(self):
        for ref in ("town-square", "the town square", "The Town Square",
                    "town square", "the-town-square"):
            e = self.eng._location_entity(ref)
            self.assertIsNotNone(e, ref)
            self.assertEqual(e.id, "the-town-square", ref)

    def test_every_named_place_resolves_by_bare_name(self):
        # "slipway" -> The Slipway (id the-dock); "causeway" -> The Causeway
        self.assertEqual(self.eng._location_entity("slipway").id, "the-dock")
        self.assertEqual(self.eng._location_entity("causeway").id, "the-causeway")

    def test_absent_and_ambiguous_places_do_not_guess(self):
        self.assertIsNone(self.eng._location_entity("nonexistent-place"))
        # "hall" is not a place here and matches nothing uniquely.
        self.assertIsNone(self.eng._location_entity("hall"))


if __name__ == "__main__":
    unittest.main()
