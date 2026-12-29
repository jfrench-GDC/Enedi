"""The blank-book table that the clause tests of requirements 14, 16, 17, 19 and 20 share."""

from tests.test_m2_journeys import Seated, Table, _document


def change(resource, by, **more):
    return {"do": "change", "resource": resource, "by": by, **more}


class Clauses(Seated):
    def table(self, journeys, *, rolls=None, scene=None, world=None, kit=None, name="book",
              seed=7, profile=None, **sections):
        ruleset = self.publish(_document(journeys, **sections), world=world, kit=kit, name=name,
                               **(profile or {}))
        return Table(ruleset, rolls=rolls, scene=scene, seed=seed)

    def won(self, table, *command):
        return table.play(*command)["outcome"]["id"] == "success"

    def carried(self, table, actor="ada"):
        return [(row["label"], bool(row.get("worn"))) for row in table.panel(actor)["journey"].get("items", [])]

    def reloaded(self, table):
        shown = {actor: table.panel(actor) for actor in ("ada", "bo")}
        table.reload()
        self.assertEqual({actor: table.panel(actor) for actor in ("ada", "bo")}, shown)
