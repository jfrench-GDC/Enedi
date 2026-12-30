"""Live actions for a procedure-backed book, using the existing seated action channel."""
import json
from copy import deepcopy

from . import core_bridge, procedures
from .contract import digest_of
from .procedures import ProcedureError


def _numeric_total(faces) -> int:
    return sum(face for face in faces if isinstance(face, int) and not isinstance(face, bool))


def pin(document, revision):
    doc = procedures.runnable(document)
    if not revision:
        raise ValueError("Missing procedure revision")
    return {"kind": "procedures", "revision": revision, "document": doc,
            "digest": digest_of(doc)}


class TableRunner(procedures.Runner):
    """The seated table rolls with the campaign roller.

    A new campaign pins the Rust executor when it is installed. That executor
    stops at each roll and takes the faces this roller just drew. An older
    save with no executor stays on Python, which draws in ``_faces_for``.
    """

    def __init__(self, engine):
        super().__init__(engine.procedure_doc)
        self.engine = engine
        self.restore_campaign(engine.campaign.procedure_state)
        self.journey = _journey(engine, self.doc)
        self.done_procs = list(engine.campaign.procedure_state.get("done_procs", []))
        self.scenario_facts = {f.id for f in engine.campaign.facts}
        self.roller = engine.roller
        self.draws = []
        # Numbers a sheet should give and does not, by character. Rust refuses to read them.
        self.unread = {}
        self.linked = {rid: meta for rid, meta in self.resources.items() if meta.get("read") == "linked"}
        if self.linked:
            # The sheet is the only home of these, and anyone may have changed it since.
            held = {key[0] for key in self.values if key[-1] in self.linked}
            for row in engine.campaign.entities.values():
                if row.kind == "pc" or row.id in held:
                    self._read_sheet(row.id, self.linked)

    def to_dict(self) -> dict:
        body = super().to_dict()
        if any(self.unread.values()):
            body["unread"] = {actor: dict(rows) for actor, rows in self.unread.items() if rows}
        if self.journey is not None:
            body["journey"] = self.journey
        return body

    def ensure_actor(self, actor: str) -> None:
        """Seed each personal balance once, preserving stored values on reload."""
        self._read_dice(actor)
        pending = {
            rid: meta for rid, meta in self.resources.items()
            if meta.get("sheet") is not None
            and (
                (actor, rid) not in self.values
                or meta.get("read") in ("execution", "linked")
            )
        }
        self._read_sheet(actor, pending)
        super().ensure_actor(actor)
        for rid in self.unread.get(actor, ()):
            self.values.pop((actor, rid), None)

    def _read_dice(self, actor: str) -> None:
        """A book may keep each character's own dice on their sheet."""
        kept = _sheet_dice(self.doc)
        entity = self.engine.campaign.entities.get(actor)
        if kept and entity is not None:
            self.dice[actor] = [
                {"id": str(die.get("id") or f"die-{n}"), "cap": kept["cap"],
                 "faces": [dict(face or {}) for face in die.get("faces") or []]}
                for n, die in enumerate(entity.data.get(kept["sheet"]) or [], 1)
            ]

    def _read_sheet(self, actor: str, pending: dict) -> None:
        if pending:
            entity = self.engine.campaign.entities.get(actor)
            if _campaign_executor(self.engine) == core_bridge.RUST:
                sheet = core_bridge.sheet_read(pending, getattr(entity, "data", None) or {})
                self.values.update({(actor, rid): value for rid, value in sheet["values"].items()})
                still = {rid: why for rid, why in self.unread.get(actor, {}).items() if rid not in pending}
                self.unread[actor] = {**still, **sheet["unread"]}
            else:
                for rid, meta in pending.items():
                    value = _resolve_sheet(entity, meta["sheet"])
                    if value is not None:
                        self.values[(actor, rid)] = int(value)
                    elif meta.get("missing") == "required":
                        raise procedures.ProcedureError(
                            "The sheet has no required number for " + meta.get("label", rid)
                        )

    def _faces_for(self, name, count, sides, die=None):
        if die is not None:
            if not 1 <= count <= 100:
                raise procedures.ProcedureError("Invalid action dice")
            faces = procedures.roll_supply(self.roller, list(die.get("faces") or []), count)
            self.draws.append((procedures.supply_total(list(die.get("faces") or [])), faces))
            return faces
        if not 1 <= count <= 100 or not 2 <= sides <= 1000:
            raise procedures.ProcedureError("Invalid action dice")
        faces = [self.roller.roll(f"1d{sides}").total for _ in range(count)]
        self.draws.append((sides, faces))
        return faces


def _up(engine, row) -> bool:
    """Whether someone is still up. A book may let health run lower than nought."""
    doc = engine.procedure_doc if isinstance(engine.procedure_doc, dict) else {}
    lowest = next((held["out_at"] for held in doc.get("resources") or []
                   if "out_at" in held and (held.get("sheet") or {}).get("entry") == "hp"), 0)
    if lowest == 0 or row.hp is None:
        return bool(row.alive())
    return row.hp > lowest and "dead" not in (row.conditions or [])


def _journey(engine, doc):
    """The saved journey and who is here. Rust opens it, reads it and moves it on."""
    if not isinstance(doc, dict) or not doc.get("journeys"):
        return None
    from .engine import Engine

    journey = deepcopy((engine.campaign.procedure_state or {}).get("journey") or {})
    journey.setdefault("seed", str(engine.campaign.seed if engine.campaign.seed is not None
                                   else engine.campaign.id))
    journey["cast"] = {
        row.id: {
            "kind": row.kind, "name": row.name, "alive": _up(engine, row),
            "location": (Engine._actor_here(engine, row) if row.kind == "pc"
                         else row.data.get("location") or ""),
            "template": str(row.data.get("template") or ""),
            "hidden": bool(row.data.get("hidden")),
            "numbers": {key: value for key, value in row.data.items()
                        if isinstance(value, int) and not isinstance(value, bool)},
            "damage": str(row.data.get("damage") or ""),
        }
        for row in engine.campaign.entities.values() if row.kind in ("pc", "npc", "enemy")
    }
    return journey


def _keep_journey(engine, state, receipt) -> None:
    """Store the journey, and stand each traveller in the place it names."""
    body = receipt.get("state") if isinstance(receipt.get("state"), dict) else {}
    journey = body.get("journey")
    if not isinstance(journey, dict):
        return
    state["journey"] = deepcopy(journey)
    entities = engine.campaign.entities
    for actor, place in (journey.get("at") or {}).items():
        stands = entities.get(place)
        if actor in entities and stands is not None and stands.kind == "location":
            entities[actor].data["location"] = place
            engine.learn_places(actor, [place])
    for actor in journey.get("down") or []:
        if actor in entities and entities[actor].kind != "pc":
            entities[actor].data["hp"] = 0
    here = {str(row.data.get("location") or "") for row in entities.values() if row.kind == "pc"}
    if len(here) == 1 and "" not in here:
        engine.campaign.current_location = here.pop()


def _sheet_dice(document) -> dict | None:
    return next((row for row in (document or {}).get("dice") or [] if row.get("sheet")), None)


def _keep_sheets(engine, state, source) -> None:
    """Write each balance that lives on a sheet back to it.

    Lost and regained hit points go through the table's own damage and healing, so
    a character who falls is down and a finished foe counts as beaten.
    """
    document = engine.procedure_doc if isinstance(engine.procedure_doc, dict) else {}
    kept = _sheet_dice(document)
    for actor, dice in (state.get("dice") or {}).items() if kept else ():
        if actor in engine.campaign.entities:
            engine.campaign.entities[actor].data[kept["sheet"]] = [
                {"id": die["id"], "faces": deepcopy(die["faces"])} for die in dice]
    linked = {row["id"]: row for row in document.get("resources") or [] if row.get("read") == "linked"}
    if not linked:
        return
    held: dict = {}
    for key, value in (state.get("values") or {}).items():
        actor, *_middle, name = json.loads(key) if isinstance(key, str) else key
        table = str(name).partition(".")[0]
        if (name in linked or (linked.get(table) or {}).get("each")) and actor in engine.campaign.entities:
            held.setdefault(actor, {})[name] = value
    for actor, values in held.items():
        row = engine.campaign.entities[actor]
        changed = core_bridge.sheet_write(linked, row.data, values)
        after, before = changed.pop("hp", None), row.hp
        row.data.update(changed)
        if after is None:
            continue
        if before is not None and after < before:
            engine.apply_damage(actor, before - after, source=source)
        elif before is not None:
            engine.heal(actor, after - before, source=source)
        # The game sets its own floor and ceiling, such as ten below zero.
        row.data["hp"] = after
        if after > 0 and "down" in (row.data.get("conditions") or []):
            row.data["conditions"] = [name for name in row.data["conditions"] if name != "down"]


def travel_action(engine, actor, location) -> str:
    """The authored action that walks this character there. Empty without a travel map.

    Walking any other way would skip what the author asked for the journey.
    """
    from .engine import EngineError

    book = (engine.procedure_doc or {}).get("journeys") if isinstance(engine.procedure_doc, dict) else None
    member = engine.campaign.entity(actor)
    if not book or not book.get("travel") or member is None or member.kind != "pc":
        return ""
    shown = panel(engine, member)
    here = ((shown.get("journey") or {}).get("place") or {}).get("id")
    place = engine._location_entity(location)
    if place is not None and place.id == here:
        return ""
    ways = {f"travel-{way['id']}" for row in book.get("places") or [] if row.get("id") == here
            for way in row.get("ways") or [] if place is not None and way.get("to") == place.id}
    offers = [row for row in shown.get("actions") or [] if row["id"] in ways]
    if not offers:
        raise EngineError("There is no way there from here")
    return next((row for row in offers if not row["blocked"]), offers[0])["id"]


def _said(events) -> list:
    """The author's own lines, in the order the rule said them."""
    return [str(row["payload"]["text"]) for row in events or []
            if isinstance(row, dict) and row.get("id") == "say"]


def _resolve_sheet(entity, binding):
    """Read one authored sheet binding. Unknown shapes return None."""
    if not isinstance(binding, dict) or len(binding) != 1:
        return None
    kind, name = next(iter(binding.items()))
    from . import blank_play

    if kind in ("field", "track"):
        return _sheet_number(entity, kind, str(name))
    if kind == "entry":
        return _sheet_entry(getattr(entity, "data", None) or {}, str(name))
    if kind == "modifier":
        return blank_play.acting_modifier(entity, str(name))
    if kind == "skill":
        return blank_play.acting_skill(entity, str(name))
    if kind == "stat":
        return blank_play.acting_stat(entity, str(name))
    if kind == "action":
        return blank_play.acting_action(entity, str(name))
    if kind == "investigative":
        return blank_play.acting_investigative(entity, str(name))
    if kind == "attribute":
        return blank_play.acting_rank(entity, str(name))
    if kind == "fate_points":
        return blank_play.acting_fate(entity) if name is True else None
    if kind == "stress":
        return blank_play.acting_stress(entity) if name is True else None
    if kind == "retrieve_bonus":
        return blank_play.acting_retrieve_bonus(entity) if name is True else None
    if kind in ("hp", "max_hp", "surges", "hit_dice"):
        value = (getattr(entity, "data", None) or {}).get(kind)
        return value if isinstance(value, int) and not isinstance(value, bool) else None
    return None


def _sheet_entry(data, path):
    """The number at a path such as ``abilities.STR``, or None."""
    head, dot, rest = path.partition(".")
    if path not in data and dot and isinstance(data.get(head), dict):
        return _sheet_entry(data[head], rest)
    value = data.get(path)
    return value if isinstance(value, int) and not isinstance(value, bool) else None


def _sheet_number(entity, kind, name):
    """Read one custom sheet field or track. A missing key leaves the initial."""
    data = getattr(entity, "data", None)
    if not isinstance(data, dict) or not name:
        return None
    table = data.get("fields" if kind == "field" else "tracks")
    if not isinstance(table, dict) or name not in table:
        return None
    value = table[name]
    if value is None or value == "":
        return None
    if isinstance(value, bool) or not isinstance(value, (int, str)):
        raise core_bridge.SheetBindingError("Sheet value is not a whole number")
    try:
        return int(str(value).strip())
    except (TypeError, ValueError) as exc:
        raise core_bridge.SheetBindingError("Sheet value is not a whole number") from exc


def _other_seats(engine, actor):
    """Other living, visible, co-located player seats."""
    from .engine import Engine

    here_ent = engine.campaign.entities.get(actor)
    if here_ent is None:
        return []
    here = Engine._actor_here(engine, here_ent)
    if not here:
        return []
    seats = []
    for seat in engine.campaign.entities.values():
        if (
            seat.id != actor
            and seat.kind == "pc"
            and _up(engine, seat)
            and not seat.data.get("hidden")
            and Engine._actor_here(engine, seat) == here
        ):
            seats.append({"id": seat.id, "name": seat.name, "kind": "pc"})
    return seats


def _check_path(runner, row, path=(), bindings=None, actor=None):
    """Only expose actions with consumers on this table."""
    if row["id"] in path or len(path) >= 8:
        raise ValueError("Recursive action")
    if row.get("actor", "self") != "self" or row.get("visibility", "public") != "public":
        raise ValueError("Action needs a different provider")
    for slot in row.get("inputs", []):
        name = slot["name"]
        if name == "actor":
            continue
        if path and name in (bindings or {}):
            continue
        if path or slot.get("type") != "number" or (
            name not in runner.resources and type(runner.profile.get(name)) is not int
        ):
            raise ValueError(f"Bind the input {name} in Studio")

    def check(steps):
        for step in steps:
            op = step["op"]
            if step.get("visibility", "public") != "public":
                raise ValueError("Private action")
            if op == "roll" and step.get("instrument") in ("family", "storyteller"):
                raise ValueError("Unsupported roll instrument")
            if op == "roll" and (step.get("again") or step.get("explode")):
                sides = int(step.get("sides") or 10)
                again = step.get("again")
                threshold = int(again) if again not in (None, False, 0, "") else sides
                if not 2 <= threshold <= sides:
                    raise ValueError("Check the explosion threshold")
            if op == "branch":
                check(step.get("then") or [])
                check(step.get("else") or [])
            elif op == "repeat":
                if not 1 <= step.get("max", 1) <= 32:
                    raise ValueError("Check the loop limit")
                check(step.get("steps") or [])
            elif op == "call":
                inputs = step.get("inputs") or {}
                if "actor" in inputs or step.get("procedure") not in runner.procedures:
                    raise ValueError("Call needs safe input bindings")
                _check_path(runner, runner.procedures[step["procedure"]], path + (row["id"],), inputs, actor)
            elif op in ("adjust", "advance"):
                target = step.get("target")
                if target not in (None, "self", "party"):
                    resource = runner.resources.get(step.get("resource")) or {}
                    if (
                        op != "adjust"
                        or target != "other"
                        or step.get("track")
                        or resource.get("owner", "personal") != "personal"
                        or resource.get("other_write") is not True
                    ):
                        raise ValueError("Choose a self action")
                if step.get("track") and step["track"] not in runner.tracks_meta:
                    raise ValueError("Missing track")
                if not step.get("track") and step.get("resource") not in runner.resources:
                    raise ValueError("Missing resource")
            elif op == "choice":
                ext = step.get("external") or {}
                if not ext and not step.get("participant") and step.get("options") and all(
                    isinstance(o, dict) and isinstance(o.get("id"), str) and o["id"]
                    for o in step["options"]
                ):
                    continue
                if (step.get("participant") != "gm" or step.get("type") != "number"
                        or ext.get("timeout") != "hold" or ext.get("continuation") != "resume"):
                    raise ValueError("Missing decision provider")
            elif op in ("draw", "move"):
                seat = actor or ""
                keys = [
                    procedures._stored_key(runner.doc, runner.zones, step.get(k), seat)
                    for k in ("from", "to")
                ]
                if any(key not in runner.zones for key in keys):
                    raise ValueError("Missing card zone")
                if op == "move" and step.get("card") not in [
                    procedures._card_id(card) for card in runner.zones[keys[0]]
                ]:
                    raise ValueError("Unavailable card")
            elif op == "face" and actor:
                runner.face_room(actor, step)
            elif op == "pool" and actor:
                dice = runner.dice.get(actor) or []
                if not dice:
                    raise ValueError("no such die")
                width = len((dice[0].get("faces") or []))
                if width < 2 or any(len(die.get("faces") or []) != width for die in dice):
                    raise ValueError("dice must share a face count")
            elif op == "react":
                if not actor:
                    raise ValueError("no such die")
                runner.react_room(actor, step)
            elif op == "strike" and actor:
                runner.strike_room(actor, step)
            elif op == "condition":
                continue
            elif op == "emit":
                if step.get("for") != "scenario" or step.get("event") != "learn" or not (
                    isinstance(step.get("payload"), dict) and isinstance(step["payload"].get("fact"), str)
                    and step["payload"]["fact"].strip()
                ):
                    raise ValueError("Missing event consumer")
                if step["payload"]["fact"] not in runner.scenario_facts:
                    raise ValueError("Missing scenario fact")
            elif op not in ("roll", "read", "compare", "set", "commit"):
                raise ValueError("This step needs another table adapter")
    check(row["steps"])


def _cost(row):
    result = {}
    for cost in row.get("cost") or []:
        rid = cost["resource"]
        result[rid] = result.get(rid, 0) + cost.get("amount", 1)
    return result


def _inputs(runner, row, actor):
    values = {"actor": actor}
    for slot in row.get("inputs", []):
        key = slot["name"]
        if key != "actor":
            values[key] = runner.amount(key, actor) if key in runner.resources else runner.profile[key]
    return values


def _bound_inputs(runner, row, actor):
    """Inputs already on the seat. A missing profile key is omitted.

    ``_inputs`` raises KeyError for that key. On a rust pin the host must not
    decide the action before ``apply_command``.
    """
    values = {"actor": actor}
    for slot in (row or {}).get("inputs", []):
        key = slot["name"]
        if key == "actor" or "source" in slot:
            # Rust reads a chosen source itself.
            continue
        if key in runner.resources:
            if key not in runner.unread.get(actor, ()):
                values[key] = runner.amount(key, actor)
        elif key in runner.profile:
            values[key] = runner.profile[key]
    return values


def _blocked(engine, runner, actor, row):
    core_bridge.require_python_gameplay("eligibility")
    if engine.campaign.procedure_state.get("pending"):
        return _waiting(engine.campaign.procedure_state["pending"], actor)
    entity = engine.campaign.entities.get(actor)
    if not entity or entity.kind != "pc" or not _up(engine, entity) or runner.ended:
        return "Actor unavailable"
    try:
        runner.ensure_actor(actor)
        runner.facts = {f.id for f in engine.campaign.facts if actor in (f.known_by or [])}
        if row.get("available") is not None and not runner._truth(
            {"actor": actor, "inputs": _inputs(runner, row, actor), "captures": {}, "locals": {}}, row["available"]
        ):
            return "Requirement not met"
        _check_path(runner, row, actor=actor)
        if not any(step["op"] != "commit" for step in row["steps"]) and not row.get("cost"):
            return "Add a step in Studio"
        for rid, need in _cost(row).items():
            if runner.amount(rid, actor) - need < runner.resources[rid].get("min", 0):
                return "Insufficient " + runner.resources[rid].get("label", rid)
    except ValueError as exc:
        text = str(exc)
        if (
            text.startswith("a face may hold")
            or text.startswith(procedures.NO_INCOMING_ATTACK)
            or text.startswith("Your dice this round don't cover")
        ):
            return text
        return "Check the action bindings in Studio"
    except (KeyError, TypeError, ArithmeticError):
        return "Check the action bindings in Studio"
    return ""


def _waiting(pending, actor):
    if not pending:
        return ""
    if pending.get("kind") == "waiting_roll" or pending.get("route"):
        if pending.get("actor") == actor:
            return "Waiting for the roll"
        return "Waiting for the acting player"
    pause = ((pending.get("session") or {}).get("pause") or {})
    if pause.get("participant") == "gm":
        return "Waiting for the GM"
    if pending["actor"] == actor:
        return pause.get("prompt") or "Choose how to continue"
    seats = pause.get("participants") or []
    if actor in seats:
        if actor in (pause.get("answers") or {}):
            return "Waiting for the other seats"
        return pause.get("prompt") or "Choose at the same time."
    return "Waiting for the acting player"


def _timing_window(pause):
    """The one before or after window this pause is holding, if it is one."""
    window = (pause or {}).get("window")
    return window if window in ("before", "after") else None


def _reaction_choice(pending, actor, name):
    """The reaction or timing answer this seat may play or pass.

    A before or after window accepts play or pass. Rust decides whether the
    payment fits. This only names the answer the waiting seat is offered.
    """
    if not pending or pending.get("actor") != actor or not isinstance(name, str):
        return None
    pause = (pending.get("session") or {}).get("pause") or {}
    if pause.get("kind") != "waiting_reaction":
        return None
    if _timing_window(pause):
        return name if name in ("play", "pass") else None
    allowed = []
    procedure = pause.get("procedure")
    if isinstance(procedure, str) and procedure:
        allowed.append(procedure)
    if pause.get("optional"):
        allowed.append("pass")
    if name not in allowed:
        return None
    return name


def _reaction_rows(pending, actor):
    if not pending or pending.get("actor") != actor:
        return []
    pause = (pending.get("session") or {}).get("pause") or {}
    if pause.get("kind") != "waiting_reaction":
        return []
    if _timing_window(pause):
        return [
            {"id": "play", "label": "Play", "target": "self", "cost": {}, "targets": [], "blocked": ""},
            {"id": "pass", "label": "Pass", "target": "self", "cost": {}, "targets": [], "blocked": ""},
        ]
    rows = []
    procedure = pause.get("procedure")
    if isinstance(procedure, str) and procedure:
        rows.append({
            "id": procedure, "label": procedure, "target": "self",
            "cost": {}, "targets": [], "blocked": "",
        })
    if pause.get("optional"):
        rows.append({
            "id": "pass", "label": "Pass", "target": "self",
            "cost": {}, "targets": [], "blocked": "",
        })
    return rows


def _options(pending, actor):
    if not pending:
        return {}
    pause = pending["session"]["pause"]
    seats = pause.get("participants") or []
    outstanding = actor in seats and actor not in (pause.get("answers") or {})
    if pending["actor"] != actor and not outstanding:
        return {}
    if pause.get("participant") and not outstanding:
        return {}
    return {f'answer-{pending["decision"]}-{i}': item for i, item in enumerate(pause.get("options") or [])}


def _writes(pending, actor) -> bool:
    pause = (pending.get("session") or {}).get("pause") or {}
    return pending.get("actor") == actor and isinstance(pause.get("write"), int)


def panel(engine, pc):
    """The seat's actions. The executor is chosen before this projection is built."""
    pinned = ensure_executor(engine, persist=getattr(engine, "store", None) is not None)
    runner = TableRunner(engine)
    pending = engine.campaign.procedure_state.get("pending")
    cancel = _cancel_row(pending, pc.id)
    try:
        return _seat_projection(engine, runner, pc, pending, cancel, executor=pinned)
    except core_bridge.SheetBindingError as exc:
        return _sheet_unread(runner, exc)


def _sheet_reason(exc) -> str:
    """The refusal without the path only an author can use."""
    reason = str(exc).split(": ", 1)[-1]
    return reason[:1].upper() + reason[1:]


def _sheet_unread(runner, exc) -> dict:
    """A seat whose sheet cannot be read keeps its table. Every action says why it waits."""
    reason = _sheet_reason(exc)
    return {
        "waiting": "", "zones": [], "resources": [], "tracks": [],
        "actions": [
            {"id": row["id"], "label": row.get("label") or row["id"], "blocked": reason,
             "target": "self", "targets": []}
            for row in runner.procedures.values() if row.get("player_action") is True
        ],
    }


END_TURN_ACTION = "end-turn"
_TURN_BLOCKED = "Resolve the open choice before the turn ends"
_PLAYED = ("values", "done_procs", "pending", "zones", "cards", "dice", "pool", "blows", "wounds", "conditions", "effects")


def action_strikes(doc, proc_id) -> bool:
    """True when this procedure spends a pool point to strike another seat."""
    if not isinstance(doc, dict) or not isinstance(proc_id, str):
        return False
    for row in doc.get("procedures") or []:
        if not isinstance(row, dict) or row.get("id") != proc_id:
            continue
        return any(
            isinstance(step, dict) and step.get("op") == "strike"
            for step in (row.get("steps") or [])
        )
    return False


def _mentions_aim(node) -> bool:
    """True when a value reads the aimed seat's resource and not the actor's."""
    if isinstance(node, dict):
        if "lit" in node:
            return False
        if node.get("op") == "adjust" and node.get("target") == "other":
            return True
        ref = node.get("ref")
        if isinstance(ref, str) and ref.startswith("aim.resource."):
            return True
        return any(_mentions_aim(value) for value in node.values())
    if isinstance(node, list):
        return any(_mentions_aim(item) for item in node)
    return False


def action_opposes(doc, proc_id) -> bool:
    """True when this procedure rolls against the aimed seat's rating."""
    if not isinstance(doc, dict) or not isinstance(proc_id, str):
        return False
    for row in doc.get("procedures") or []:
        if isinstance(row, dict) and row.get("id") == proc_id:
            return _mentions_aim(row.get("steps"))
    return False


def _walk_names_another(doc, node, seen) -> bool:
    """True when a step, or a helper it calls, aims at another seat."""
    if isinstance(node, dict):
        if "lit" in node:
            return False
        op = node.get("op")
        if op == "strike":
            return True
        if op in ("adjust", "advance") and node.get("target") == "other":
            return True
        ref = node.get("ref")
        if isinstance(ref, str) and ref.startswith(("aim.resource.", "aim.zone.")):
            return True
        if op == "call":
            helper_id = node.get("procedure")
            if isinstance(helper_id, str) and helper_id not in seen:
                seen.add(helper_id)
                for row in doc.get("procedures") or []:
                    if isinstance(row, dict) and row.get("id") == helper_id:
                        if _walk_names_another(doc, row.get("steps"), seen):
                            return True
                        break
        return any(_walk_names_another(doc, value, seen) for value in node.values())
    if isinstance(node, list):
        return any(_walk_names_another(doc, item, seen) for item in node)
    return False


def _names_another(doc, proc_id) -> bool:
    """True when this procedure, or a helper it calls, aims at another seat."""
    if not isinstance(doc, dict) or not isinstance(proc_id, str):
        return False
    for row in doc.get("procedures") or []:
        if isinstance(row, dict) and row.get("id") == proc_id:
            return (row.get("target") == "other_actor"
                    or _walk_names_another(doc, row.get("steps"), {proc_id}))
    return False


def _seeds_scene_piles(doc) -> bool:
    if any(isinstance(zone, dict) and zone.get("opposed_icons")
           for zone in (doc or {}).get("zones") or []):
        return True
    return any(isinstance(row, dict) and row.get("target") == "other_actor"
               for row in (doc or {}).get("procedures") or [])


def _seed_party_piles(engine, runner) -> None:
    """Seed each seat's personal piles without reading another seat's sheet."""
    seats = []
    scene = _seeds_scene_piles(runner.doc)
    for seat in engine.campaign.entities.values():
        if seat.kind == "pc":
            seats.append(seat.id)
            procedures._seed_personal_zones(runner.doc, runner.zones, seat.id)
        elif scene and seat.kind in ("npc", "enemy"):
            procedures._seed_personal_zones(runner.doc, runner.zones, seat.id)
    runner.seats = seats


def _seat_projection(engine, runner, pc, pending, cancel, executor=None) -> dict:
    """Actions, resources, and clocks. Rust owns them once the campaign is pinned."""
    pinned = executor or (engine.campaign.procedure_state or {}).get("executor")
    runner.ensure_actor(pc.id)
    _seed_party_piles(engine, runner)
    if pinned == core_bridge.RUST:
        if not core_bridge.rust_available():
            from .engine import EngineError
            missing = core_bridge.ExecutorUnavailable(
                "EXECUTOR_UNAVAILABLE: this campaign is pinned to the Rust core")
            raise EngineError(str(missing)) from missing
        projected = core_bridge.offers(_offer_view(engine, runner, pc.id, pending))
        return {
            "waiting": projected["waiting"],
            "zones": projected["zones"],
            "actions": projected["actions"],
            "resources": projected["resources"],
            "tracks": projected["tracks"],
            **({"journey": projected["journey"]} if "journey" in projected else {}),
        }
    return {
        "waiting": _waiting(pending, pc.id),
        "zones": [
            {"id": key, "count": len(cards)}
            for key, cards in procedures.project_zones(
                runner.doc, runner.zones, pc.id,
                gm=getattr(pc, "kind", None) == "gm",
            ).items()
        ],
        "actions": _panel_actions(engine, runner, pc, pending, cancel),
        "resources": [
            {"id": rid, "label": meta.get("label", rid), "maximum": meta.get("max", 0),
             "current": runner.amount(rid, pc.id)} for rid, meta in runner.resources.items()
            if meta.get("visibility") != "gm" or getattr(pc, "kind", None) == "gm"
        ],
        "tracks": [
            {"id": tid, "label": meta.get("label", tid), "kind": "clock",
             "current": runner.values["track", tid], "maximum": meta.get("max", 0),
             "filled": runner.values["track", tid] == meta.get("max")}
            for tid, meta in runner.tracks_meta.items()
            if meta.get("visibility") != "gm" or getattr(pc, "kind", None) == "gm"
        ],
    }


def _seat_zones(engine, actor):
    """The saved screen for this seat. Rust decides which controls offer actions."""
    from .systems import profile_for

    profile = profile_for(getattr(engine.campaign, "ruleset", "") or "")
    layout = profile.get("layout")
    if not isinstance(layout, dict):
        return None
    entity = engine.campaign.entities.get(actor)
    face = "gm" if getattr(entity, "kind", None) == "gm" else "player"
    zones = layout.get(face)
    return zones if isinstance(zones, dict) else None


def _offer_view(engine, runner, actor, pending) -> dict:
    """The campaign facts the offer command needs. It does not read the database."""
    from .engine import Engine

    runner.ensure_actor(actor)
    _seed_party_piles(engine, runner)
    entity = engine.campaign.entities.get(actor)
    pause = (pending or {}).get("session") or {}
    view = {
        "actor": actor,
        "kind": getattr(entity, "kind", None),
        "location": Engine._actor_here(engine, entity) if entity else "",
        "seats": [
            {"id": seat.id, "name": seat.name, "kind": seat.kind, "alive": _up(engine, seat),
             "location": Engine._actor_here(engine, seat), "hidden": bool(seat.data.get("hidden"))}
            for seat in engine.campaign.entities.values() if seat.kind in ("pc", "enemy")
        ],
        "scene_actors": [
            {"id": other.id, "name": other.name, "kind": other.kind, "alive": _up(engine, other),
             "location": (Engine._actor_here(engine, other) if other.kind == "pc"
                          else other.data.get("location") or ""),
             "hidden": bool(other.data.get("hidden")),
             "template": str(other.data.get("template") or "")}
            for other in engine.campaign.entities.values() if other.kind in ("pc", "npc", "enemy")
        ],
        "present": entity is not None,
        "alive": bool(entity and _up(engine, entity)),
        "down": bool(entity and entity.hp is not None and not _up(engine, entity)
                     and "dead" not in (entity.conditions or [])),
        "ended": bool(runner.ended),
        "pending": None if not pending else {
            "decision": pending.get("decision"),
            "actor": pending.get("actor"),
            "pause": pause.get("pause") or {},
        },
        "procedures": list(runner.procedures.values()),
        "instruments": runner.doc.get("instruments", []),
        "resources": runner.resources,
        "tracks": runner.tracks_meta,
        "zones": dict(runner.zones),
        "zone_meta": list(runner.doc.get("zones") or []),
        "cards": list(getattr(runner, "cards", None) or runner.doc.get("cards") or []),
        "dice": runner.dice,
        "pool": runner.pool,
        "blows": runner.blows,
        "wounds": runner.wounds,
        "values": {json.dumps(list(key), ensure_ascii=False): value for key, value in runner.values.items()},
        "known_facts": sorted(
            fact.id for fact in engine.campaign.facts if actor in (fact.known_by or [])
        ),
        "scenario_facts": sorted(runner.scenario_facts),
        "done_procs": list(runner.done_procs),
        "profile": runner.profile,
    }
    if any(runner.unread.values()):
        view["unread"] = runner.unread
    shared = [row for row in runner.doc.get("conditions") or [] if row.get("other_write") is True]
    if shared:
        view["condition_meta"] = shared
    zones = _seat_zones(engine, actor)
    if zones is not None:
        view["layout"] = zones
    if runner.journey is not None:
        view.update(
            journeys=runner.doc["journeys"], journey=runner.journey,
            presents=runner.doc.get("presents"),
            conditions=runner.conditions, condition_meta=list(runner.doc.get("conditions") or []),
        )
    return view


def _panel_actions(engine, runner, pc, pending, cancel):
    """Player actions, then End turn. A procedure named end-turn keeps its own row."""
    core_bridge.require_python_gameplay("projection")
    actions = ([cancel] if cancel else []) + _reaction_rows(pending, pc.id) + [
        {"id": key, "label": item.get("label") or item["id"], "target": "self",
         "cost": {}, "targets": [], "blocked": ""}
        for key, item in _options(pending, pc.id).items()
    ] + [
        {"id": row["id"], "label": row["label"], "cost": _cost(row),
         "target": "other" if _names_another(runner.doc, row["id"]) else "self",
         "targets": _other_seats(engine, pc.id) if _names_another(runner.doc, row["id"]) else [],
         "blocked": _blocked(engine, runner, pc.id, row)}
        for row in runner.procedures.values() if row.get("player_action") is True
    ]
    if not any(row["id"] == END_TURN_ACTION for row in actions):
        actions.append({
            "id": END_TURN_ACTION, "label": "End turn", "target": "self",
            "cost": {}, "targets": [], "blocked": _TURN_BLOCKED if pending else "",
        })
    return actions


def _executor_pin(state) -> str:
    """The executor this state must keep. An unknown pin is an error, not a fallback."""
    from .engine import EngineError

    current = state.get("executor") if isinstance(state, dict) else None
    if isinstance(current, str) and current:
        if current not in core_bridge.EXECUTORS:
            raise EngineError(f"EXECUTOR_INCOMPATIBLE: {current}")
        return current
    if isinstance(state, dict) and _unpinned_play(state):
        return core_bridge.PYTHON
    return core_bridge.for_new_campaign()


def _unpinned_play(state) -> bool:
    """True when an older save already played without an executor pin.

    A parked waiting_roll on a new campaign is not that history. Other pending
    decisions and seated values still keep an unpinned save on Python.
    """
    for key in _PLAYED:
        value = state.get(key)
        if not value:
            continue
        if key == "pending" and isinstance(value, dict) and value.get("kind") == "waiting_roll":
            continue
        return True
    return False


def _campaign_executor(engine) -> str:
    """The executor pinned by the first seated action. Older plays stay on Python."""
    state = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else {}
    return _executor_pin(state)


def ensure_executor(engine, *, persist: bool = True) -> str:
    """Record the executor before the first projection or command uses it.

    A projection that cannot save, such as a fingerprint, still receives the pin
    and leaves the campaign unchanged.
    """
    raw = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else None
    pinned = _executor_pin(raw or {})
    if isinstance(raw, dict) and raw.get("executor") == pinned:
        return pinned
    if not persist:
        return pinned
    if isinstance(raw, dict):
        raw["executor"] = pinned
        state = raw
    else:
        state = {"executor": pinned}
        engine.campaign.procedure_state = state
    store = getattr(engine, "store", None)
    save = getattr(store, "save", None)
    if (
        store is not None
        and not getattr(store, "_tx_depth", 0)
        and callable(save)
        and getattr(engine, "persist", True)
    ):
        try:
            save(engine.campaign)
        except Exception:
            if isinstance(raw, dict):
                raw.pop("executor", None)
            else:
                engine.campaign.procedure_state = raw or {}
            raise
    return pinned


def _rust_apply(engine, session, command, *, roller=None, drawn=None, hold=False) -> dict:
    """Apply a rust-pinned command. A live session host owns that apply."""
    host = getattr(engine, "session_host", None)
    connection_id = getattr(engine, "session_connection_id", None)
    if host is not None and connection_id:
        from .session_host import SessionHost

        if isinstance(host, SessionHost):
            applied = host.apply_procedure(
                str(connection_id),
                command,
                session,
                roller=roller,
                drawn=drawn,
                role=str(getattr(engine, "session_role", "player") or "player"),
                hold=hold,
            )
            if applied.get("duplicate") or applied.get("session") or applied.get("status"):
                return applied
            raise ProcedureError(
                str(applied.get("message") or applied.get("code") or "REFUSED")
            )
    return core_bridge.apply_command(
        core_bridge.RUST, session, command, roller=roller, drawn=drawn, hold=hold,
    )


def _command_session(engine, runner) -> dict:
    """The runner snapshot plus the command identities already applied."""
    if runner.journey is not None:
        for seat in engine.campaign.entities.values():
            if seat.kind == "pc":
                runner.ensure_actor(seat.id)
    session = runner.to_dict()
    session["seats"] = [
        seat.id for seat in engine.campaign.entities.values() if seat.kind == "pc"
    ]
    state = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else {}
    log = state.get("command_log")
    if isinstance(log, dict) and log:
        session["command_log"] = log
    pending = state.get("pending")
    if isinstance(pending, dict) and not isinstance(session.get("pause"), dict):
        pause = (pending.get("session") or {}).get("pause")
        if isinstance(pause, dict):
            session["pause"] = pause
    return session


def _keep_command_log(state, session, result) -> None:
    """Remember a finished command so the same id cannot change the table again.

    The stored row is the executor record. It keeps the request, the sequence,
    and the outcome. A digest alone cannot be replayed.
    """
    if not isinstance(state, dict) or result.get("duplicate"):
        return
    log = {}
    for source in (session, result):
        found = source.get("command_log") if isinstance(source, dict) else None
        if isinstance(found, dict):
            log.update(found)
    receipt = result.get("receipt") if isinstance(result.get("receipt"), dict) else {}
    command_id = receipt.get("id")
    digest = receipt.get("digest")
    if isinstance(command_id, str) and command_id and isinstance(digest, str) and digest:
        current = log.get(command_id)
        entry = dict(current) if isinstance(current, dict) else {}
        entry["digest"] = digest
        log[command_id] = entry
    if log:
        state["command_log"] = log


def seed_replay_executor(engine, original) -> None:
    """Replay starts on the executor the saved campaign finished with."""
    state = original.procedure_state if isinstance(original.procedure_state, dict) else {}
    engine.campaign.procedure_state = {"executor": _executor_pin(state)}


_STATE_KEYS = ("values", "fired", "unlocked", "ended", "zones", "cards", "conditions", "effects", "revealed")


def _state_patch(session, receipt, executor) -> dict:
    """The procedure state the command resolved. The host only pins the executor."""
    patch = receipt.get("state") if isinstance(receipt.get("state"), dict) else None
    if patch is None:
        state = {key: session[key] for key in _STATE_KEYS if key != "cards" and key in session}
        if session.get("cards") is not None:
            state["cards"] = session["cards"]
        state["done_procs"] = list(dict.fromkeys(session["done_procs"]))
        if session.get("dice") is not None:
            state["dice"] = session["dice"]
        if session.get("pool") is not None:
            state["pool"] = session["pool"]
        if session.get("blows") is not None:
            state["blows"] = session["blows"]
        if session.get("wounds") is not None:
            state["wounds"] = session["wounds"]
    else:
        state = {key: patch.get(key) for key in _STATE_KEYS if key != "cards"}
        if patch.get("cards") is not None:
            state["cards"] = patch["cards"]
        state["done_procs"] = list(patch.get("done_procs") or [])
        if patch.get("dice") is not None:
            state["dice"] = patch["dice"]
        if patch.get("pool") is not None:
            state["pool"] = patch["pool"]
        if patch.get("blows") is not None:
            state["blows"] = patch["blows"]
        if patch.get("wounds") is not None:
            state["wounds"] = patch["wounds"]
        if isinstance(patch.get("journey"), dict):
            state["journey"] = patch["journey"]
    state["executor"] = executor
    return state


def _fact_ids(engine) -> list:
    """Facts this scenario can grant. The command refuses any other learn event."""
    return [fact.id for fact in engine.campaign.facts]


def advance_turn(engine) -> dict:
    """End the turn through the action log so replay expires the same conditions."""
    from .session import execute_action

    return execute_action({"type": "advance_turn"}, engine)


def _apply_turn(engine, command_id=None) -> dict:
    """Count down timed effects and conditions. The caller records the command."""
    from .engine import EngineError

    executor = ensure_executor(engine)
    if executor != core_bridge.RUST and engine.campaign.procedure_state.get("pending"):
        raise EngineError(_TURN_BLOCKED)
    runner = TableRunner(engine)
    if executor == core_bridge.RUST:
        runner.external_roller = True
    command = {"schema": core_bridge.COMMAND_SCHEMA, "type": "end_turn"}
    if command_id:
        command["id"] = str(command_id)
    session_in = _command_session(engine, runner)
    try:
        ticked = (
            _rust_apply(engine, session_in, command)
            if executor == core_bridge.RUST
            else core_bridge.apply_command(executor, session_in, command)
        )
    except ProcedureError as exc:
        raise EngineError(str(exc)) from exc
    if ticked.get("duplicate"):
        state = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else {}
        return {
            "kind": "advance_turn",
            "label": "End turn",
            "outcome": {"id": "turn", "label": "Turn ended"},
            "conditions": list(state.get("conditions") or []),
            "effects": list(state.get("effects") or []),
            "events": [],
            "duplicate": True,
        }
    session = ticked.get("session") if isinstance(ticked.get("session"), dict) else {}
    state = dict(engine.campaign.procedure_state or {})
    receipt = ticked.get("receipt") if isinstance(ticked.get("receipt"), dict) else {}
    if runner.journey is not None:
        # The end of a turn moves clocks, balances and piles in a journey.
        state.update(_state_patch(session, receipt, executor))
    for key in ("conditions", "effects"):
        state[key] = deepcopy(session.get(key) if key in session else ticked.get(key) or [])
    state["executor"] = executor
    _keep_command_log(state, session_in, ticked)
    previous = deepcopy(engine.campaign.__dict__)
    persist = engine.persist
    try:
        engine.persist = False
        engine.campaign.procedure_state = state
        if runner.journey is not None:
            _keep_journey(engine, state, receipt)
            _keep_sheets(engine, state, "End turn")
            for seat in [row for row in engine.campaign.entities.values() if row.kind == "pc"]:
                learned = [fact for fact in receipt.get("grants") or []
                           if engine._impart_fact_id(seat, fact)]
                if learned:
                    engine._on_facts_learned(seat, learned)
        engine.persist = persist
        engine._save()
    except Exception:
        engine.campaign.__dict__.update(previous)
        raise
    finally:
        engine.persist = persist
    says = _said(ticked.get("events"))
    return {
        **({"says": says} if says else {}),
        "kind": "advance_turn",
        "label": "End turn",
        "outcome": {"id": "turn", "label": "Turn ended"},
        "conditions": state.get("conditions") or [],
        "effects": state.get("effects") or [],
        "events": list(ticked.get("events") or []),
    }


def _cancel_row(pending, actor):
    """A hold that has not started can be declined by the seat that must release it."""
    if not pending or pending.get("actor") != actor:
        return None
    pause = (pending.get("session") or {}).get("pause") or {}
    if pause.get("participant") == "gm" or not pause.get("automation"):
        return None
    return {"id": "cancel", "label": "Cancel", "target": "self", "cost": {}, "targets": [], "blocked": ""}


def perform(engine, actor, name, command_id=None, target=None, text=None):
    from .engine import EngineError

    executor = ensure_executor(engine)
    if name == END_TURN_ACTION:
        return _apply_turn(engine, command_id=command_id)
    pending = engine.campaign.procedure_state.get("pending")
    if isinstance(pending, dict) and pending.get("kind") == "waiting_roll":
        raise EngineError(_waiting(pending, actor))
    if executor == core_bridge.RUST and pending and isinstance(name, str):
        pause = (pending.get("session") or {}).get("pause") or {}
        # Rust accepts or refuses the answer. This path does not recompute
        # which options are legal, or whether the window can be paid.
        if pause.get("kind") == "waiting_reaction":
            choice = {"option": "cancel", "actor": actor} if name == "cancel" else {
                "reaction": name, "actor": actor,
            }
            return _resume(engine, pending, choice, command_id=command_id)
    if pending and name == "cancel":
        row = _cancel_row(pending, actor)
        if not row:
            raise EngineError(_waiting(pending, actor))
        return _resume(engine, pending, {"option": "cancel"}, command_id=command_id)
    if pending and _reaction_choice(pending, actor, name):
        return _resume(engine, pending, {"reaction": name}, command_id=command_id)
    if pending and name == f'answer-{pending.get("decision")}-write' and _writes(pending, actor):
        return _resume(engine, pending, {"text": text}, command_id=command_id)
    if pending:
        item = _options(pending, actor).get(name) if isinstance(name, str) else None
        if not item:
            raise EngineError(_waiting(pending, actor))
        choice = {"option": item["id"]}
        pause = (pending.get("session") or {}).get("pause") or {}
        if pause.get("participants"):
            choice["actor"] = actor
        return _resume(engine, pending, choice, command_id=command_id)
    runner = TableRunner(engine)
    row = runner.procedures.get(name) if isinstance(name, str) else None
    if executor == core_bridge.RUST:
        return _play_rust(engine, runner, actor, name, row, command_id, target)
    if not row or row.get("player_action") is not True:
        raise EngineError("Unknown action")
    runner.ensure_actor(actor)
    _seed_party_piles(engine, runner)
    reason = _blocked(engine, runner, actor, row)
    if reason:
        raise EngineError(reason)
    if _names_another(runner.doc, name):
        if target in (None, ""):
            raise EngineError("no target")
        if target == actor:
            raise EngineError("Choose another actor")
        if not any(seat["id"] == target for seat in _other_seats(engine, actor)):
            raise EngineError("No available target")
        runner.aim = str(target)
        try:
            runner.ensure_actor(str(target))
        except ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        except (ValueError, TypeError, KeyError, ArithmeticError) as exc:
            raise EngineError("Check the action bindings in Studio") from exc
    try:
        result = runner.start(name, _inputs(runner, row, actor), actor=actor)
    except ProcedureError as exc:
        raise EngineError(str(exc)) from exc
    except (ValueError, TypeError, KeyError, ArithmeticError) as exc:
        raise EngineError("Check the action bindings in Studio") from exc
    return _settle(engine, runner, row, actor, result, executor)


def _play_rust(engine, runner, actor, name, row, command_id, target=None, keep_seat=False):
    """Submit the action. Rust accepts or refuses it; Python does not decide."""
    from .engine import EngineError

    pending = engine.campaign.procedure_state.get("pending")
    try:
        runner.ensure_actor(actor)
    except core_bridge.SheetBindingError as exc:
        raise EngineError(_sheet_reason(exc)) from exc
    _seed_party_piles(engine, runner)
    view = _offer_view(engine, runner, actor, pending)
    if keep_seat:
        # A round that started while the actor lived still finishes its clock
        # after a lethal toll. Catalog `_tick_clock` does not re-check life.
        view["present"] = True
        view["alive"] = True
        view["ended"] = False
    command = {
        "schema": core_bridge.COMMAND_SCHEMA,
        "type": "play",
        "procedure": name if isinstance(name, str) else "",
        "actor": actor,
        "view": view,
        "inputs": _bound_inputs(runner, row, actor),
        "listeners": runner.listeners,
        "break_after_pay": bool(runner.break_after_pay),
        "facts": _fact_ids(engine),
    }
    if target not in (None, "") and (target != actor or _names_another(runner.doc, name)):
        command["target"] = target
    if target not in (None, "", actor):
        # Do not inspect a private sheet until Rust offers that seat. The
        # executor still checks the target again on submission and resume.
        try:
            actions = core_bridge.offers(dict(command["view"], include_sheet_request=True))["actions"]
        except ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        offered = next((item for item in actions if item["id"] == name), None)
        if (offered and offered.get("target_sheet") and not offered["blocked"]
                and any(t["id"] == target for t in offered["targets"])):
            try:
                runner.ensure_actor(str(target))
            except core_bridge.SheetBindingError as exc:
                raise EngineError("No available target") from exc
    # A topic's target is whoever it is asked of, so nobody chose them above.
    person = ((row or {}).get("journey") or {}).get("with")
    if person in engine.campaign.entities and _names_another(runner.doc, name):
        try:
            runner.ensure_actor(person)
        except core_bridge.SheetBindingError as exc:
            raise EngineError("No available target") from exc
    if command_id:
        command["id"] = str(command_id)
    runner.external_roller = True
    session = _command_session(engine, runner)
    # The offer list already used this seat's facts. The executor has to see the same set.
    session["facts"] = sorted(
        fact.id for fact in engine.campaign.facts if actor in (fact.known_by or [])
    )
    try:
        result = _rust_apply(
            engine, session, command, roller=engine.roller,
            hold=bool(getattr(engine, "hold_roll_pause", False)),
        )
    except ProcedureError as exc:
        raise EngineError(str(exc)) from exc
    except (ValueError, TypeError, KeyError, ArithmeticError) as exc:
        raise EngineError("Check the action bindings in Studio") from exc
    if result.get("duplicate"):
        resolution = (result.get("receipt") or {}).get("resolution") or {}
        return {
            "kind": "kernel_action",
            "actor": actor,
            "action": name if isinstance(name, str) else "",
            "label": row["label"] if row else name,
            "outcome": {
                "id": resolution.get("id") or "resolved",
                "label": resolution.get("label") or "Resolved",
            },
            "duplicate": True,
        }
    if not row or row.get("player_action") is not True:
        raise EngineError("Unknown action")
    return _settle(engine, runner, row, actor, result, core_bridge.RUST, command=command)


def gm_prompt(campaign):
    pending = campaign.procedure_state.get("pending")
    if not pending:
        return None
    pause = pending["session"]["pause"]
    if pause.get("automation") and pause.get("participant") == "gm":
        return {"decision": pending["decision"], "prompt": pause.get("prompt") or "Approve this action before it runs.",
                "actor": pending["actor"], "automation": pause["automation"],
                "allowed": ["Approve"], "min": None, "max": None}
    if pause.get("participant") != "gm":
        return None
    domain = pause["external"].get("domain")
    limits = domain if isinstance(domain, dict) else {}
    return {"decision": pending["decision"], "prompt": pause["prompt"],
            "actor": pending["actor"], "min": limits.get("min"), "max": limits.get("max"),
            "allowed": pause["external"].get("allowed")}


def _command_id(value) -> str | None:
    if isinstance(value, str) and value:
        return value
    return None


def _replay_host_settled(engine, command_id, spec):
    """A committed host receipt returns the desk outcome after the choice closed."""
    host = getattr(engine, "session_host", None)
    replay = getattr(host, "replay_settled", None)
    if not command_id or not callable(replay):
        return None
    return replay(str(command_id), spec)


def _remember_host_settled(engine, command_id, spec, result) -> None:
    host = getattr(engine, "session_host", None)
    remember = getattr(host, "remember_settled", None)
    if command_id and callable(remember):
        remember(str(command_id), spec, result)


def cancel(engine, decision, command_id=None, *, record=True):
    """Decline an open hold. A choice that already started stays until it is answered."""
    from .engine import EngineError
    from .session import atomic_play, replay_seated

    command_id = _command_id(command_id)
    spec = {"type": "procedure_cancel", "decision": decision}
    if command_id:
        spec["command_id"] = command_id
    if record:
        prior = replay_seated(engine, spec)
        if prior is not None:
            return prior
    prior = _replay_host_settled(engine, command_id, spec)
    if prior is not None:
        return prior
    from .session import _hold_host_state, _restore_host_state

    held_host = _hold_host_state(engine)
    try:
        pending = engine.campaign.procedure_state.get("pending")
        if not pending or pending["decision"] != decision:
            raise EngineError("That decision is no longer open")
        pause = pending["session"]["pause"]
        if not pause.get("automation"):
            raise EngineError("This choice stays open until it is answered")
        with atomic_play(engine):
            result = _resume(engine, pending, {"option": "cancel"}, command_id=command_id)
            if record:
                stored = dict(spec)
                if pending.get("actor"):
                    stored["actor"] = pending["actor"]
                _remember_host_settled(engine, command_id, stored, result)
                from .session import _command_identity, _commit_play_step

                logged = {"type": "procedure_cancel", "actor": pending.get("actor")}
                digest = None
                if command_id:
                    logged["command_id"] = command_id
                    _, digest = _command_identity(spec)
                _commit_play_step(
                    engine, logged, ok=True, chooser="gm",
                    receipt=_play_receipt(engine, result),
                    command_id=command_id, digest=digest, result=result,
                )
            return result
    except EngineError as exc:
        _restore_host_state(engine, held_host)
        _keep_refusal(engine, spec, command_id, exc, record=record)
        raise
    except Exception:
        _restore_host_state(engine, held_host)
        raise


def answer(engine, decision, value, command_id=None, *, record=True, actor=None):
    """Called by the GM action handler, under the table mutation lock.

    ``record`` is false when ``execute_action`` already owns the command id, so
    the same answer is not stored twice.
    """
    from .engine import EngineError
    from .session import atomic_play, replay_seated

    command_id = _command_id(command_id)
    spec = {"type": "procedure_answer", "decision": decision, "value": value}
    if command_id:
        spec["command_id"] = command_id
    if record:
        prior = replay_seated(engine, spec)
        if prior is not None:
            return prior
    prior = _replay_host_settled(engine, command_id, spec)
    if prior is not None:
        return prior
    from .session import _hold_host_state, _restore_host_state

    held_host = _hold_host_state(engine)
    try:
        pending = engine.campaign.procedure_state.get("pending")
        if not pending or pending["decision"] != decision:
            raise EngineError("That decision is no longer open")
        pause = pending["session"]["pause"]
        executor = ensure_executor(engine)
        with atomic_play(engine):
            choice = {"value": value}
            pause = pending["session"]["pause"]
            if actor and pause.get("participants"):
                choice = {"option": value, "actor": actor}
            if executor == core_bridge.RUST:
                result = _resume(engine, pending, choice, command_id=command_id)
            elif pause.get("automation"):
                if pause.get("participant") != "gm":
                    raise EngineError("The acting player resolves this")
                if str(value).strip().lower() not in {"proceed", "approve", "continue"}:
                    raise EngineError("Approve the action to continue")
                result = _resume(engine, pending, {"option": "proceed"}, command_id=command_id)
            elif pause.get("participant") != "gm" or type(value) is not int or procedures._external_value(pause, value) is None:
                raise EngineError("Choose an integer within the requested range")
            else:
                result = _resume(engine, pending, {"value": value}, command_id=command_id)
            if record:
                stored = dict(spec)
                if pending.get("actor"):
                    stored["actor"] = pending["actor"]
                _remember_host_settled(engine, command_id, stored, result)
                from .session import _command_identity, _commit_play_step

                logged = {"type": "procedure_answer", "value": value, "actor": pending.get("actor")}
                digest = None
                if command_id:
                    logged["command_id"] = command_id
                    _, digest = _command_identity(spec)
                _commit_play_step(
                    engine, logged, ok=True, chooser="gm",
                    receipt=_play_receipt(engine, result),
                    command_id=command_id, digest=digest, result=result,
                )
            return result
    except EngineError as exc:
        _restore_host_state(engine, held_host)
        _keep_refusal(engine, spec, command_id, exc, record=record)
        raise
    except Exception:
        _restore_host_state(engine, held_host)
        raise


def _keep_refusal(engine, spec, command_id, exc, *, record) -> None:
    """A delivered rules refusal and its replay entry commit together."""
    if not record or not command_id or str(exc) == "command payload conflict":
        return
    from .session import _command_identity, _commit_refusal

    _, digest = _command_identity(spec)
    _commit_refusal(engine, spec, command_id, digest, str(exc), "gm")


def _play_receipt(engine, result) -> dict:
    from .session import _stored_receipt

    return _stored_receipt(engine, result)


def _resume(engine, pending, choice, command_id=None):
    session = deepcopy(pending["session"])
    session["document"] = engine.procedure_doc
    present = _journey(engine, engine.procedure_doc)
    if present is not None and isinstance(session.get("journey"), dict):
        session["journey"]["cast"] = present["cast"]
    state = engine.campaign.procedure_state if isinstance(engine.campaign.procedure_state, dict) else {}
    if isinstance(state.get("command_log"), dict):
        session["command_log"] = state["command_log"]
    executor = ensure_executor(engine)
    if executor == core_bridge.RUST:
        runner = TableRunner(engine)
        runner.draws = list(pending.get("draws") or [])
        kind = "cancel" if (choice or {}).get("option") == "cancel" else "answer"
        command = {
            "schema": core_bridge.COMMAND_SCHEMA,
            "type": kind,
            "choice": choice,
            "facts": _fact_ids(engine),
        }
        view_actor = pending["actor"]
        if isinstance(choice, dict) and choice.get("actor"):
            view_actor = choice["actor"]
            command["actor"] = choice["actor"]
        if session.get("aim") and kind == "answer":
            command["view"] = _offer_view(engine, runner, view_actor, pending)
        if command_id:
            command["id"] = str(command_id)
        try:
            hold = bool(getattr(engine, "hold_roll_pause", False))
            result = (
                _rust_apply(
                    engine, session, command, roller=engine.roller, drawn=runner.draws,
                    hold=hold,
                )
                if executor == core_bridge.RUST
                else core_bridge.apply_command(
                    executor, session, command, roller=engine.roller, drawn=runner.draws,
                    hold=hold,
                )
            )
        except ProcedureError as exc:
            from .engine import EngineError
            raise EngineError(str(exc)) from exc
        return _settle(
            engine, runner, runner.procedures[pending["name"]], pending["actor"],
            result, executor, command=command,
        )
    runner = TableRunner(engine)
    runner.__dict__.update(procedures.Runner.from_dict(session).__dict__)
    runner.draws = list(pending["draws"])
    frame = runner.stack[-1]
    frame["mem"].setdefault(frame["waiting_key"], {"phase": "ready"})["value"] = choice
    runner.pause = None
    return _settle(engine, runner, runner.procedures[pending["name"]], pending["actor"], runner._drive(), executor)


def _told(outputs):
    margin = outputs.get("margin")
    told = {"outputs": dict(outputs)}
    if isinstance(margin, (int, float)) and not isinstance(margin, bool):
        told["margin"] = margin
    return told


def _settle(engine, runner, row, actor, result, executor, command=None):
    from .engine import EngineError
    from .state import EventRecord, RollRecord, new_id, now

    name = row["id"]
    campaign = engine.campaign
    session = result["session"]
    receipt = result.get("receipt") if isinstance(result.get("receipt"), dict) else {}
    resolution = receipt.get("resolution") if isinstance(receipt.get("resolution"), dict) else {}
    drawn = ([(row["sides"], list(row["faces"])) for row in receipt["rolls"]]
             if isinstance(receipt.get("rolls"), list) else list(runner.draws))
    state = _state_patch(session, receipt, executor)
    _keep_command_log(state, session, result)
    if result["status"] in ("waiting_choice", "waiting_participant", "waiting_reaction", "waiting_roll"):
        previous_pending = (campaign.procedure_state or {}).get("pending") if isinstance(
            campaign.procedure_state, dict) else None
        decision = new_id("decision")
        pause = session.get("pause") if isinstance(session.get("pause"), dict) else {}
        if (
            isinstance(previous_pending, dict)
            and previous_pending.get("decision")
            and (pause.get("participants") or [])
            and ((previous_pending.get("session") or {}).get("pause") or {}).get("key") == pause.get("key")
        ):
            decision = previous_pending["decision"]
            actor = previous_pending.get("actor") or actor
        state["pending"] = {"decision": decision, "actor": actor, "name": name,
                            "draws": drawn,
                            "session": {k: v for k, v in session.items() if k != "document"}}
        if result["status"] == "waiting_roll":
            state["pending"]["kind"] = "waiting_roll"
            state["pending"]["route"] = "procedure"
            pause = state["pending"]["session"].get("pause")
            if not isinstance(pause, dict):
                state["pending"]["session"]["pause"] = {
                    "kind": "waiting_roll", "prompt": "Waiting for the roll",
                    "participant": actor,
                }
            else:
                pause.setdefault("kind", "waiting_roll")
            held = {key: value for key, value in result.items() if key != "command"}
            held["session"] = state["pending"]["session"]
            resume = {"result": held}
            if isinstance(command, dict):
                resume["command"] = deepcopy(command)
            state["pending"]["resume"] = resume
        previous = campaign.procedure_state
        campaign.procedure_state = state
        try:
            engine._save()
        except Exception:
            campaign.procedure_state = previous
            raise
        label = resolution.get("label") if resolution.get("id") == "waiting" else None
        return {"kind": "kernel_action", "actor": actor, "action": name, "label": row["label"],
                "outcome": {"id": "waiting", "label": label or _waiting(state["pending"], actor)}}
    if result["status"] == "cancelled":
        previous = campaign.procedure_state
        campaign.procedure_state = state
        try:
            engine._save()
        except Exception:
            campaign.procedure_state = previous
            raise
        label = resolution.get("label") if resolution.get("id") == "cancelled" else "Cancelled"
        return {"kind": "kernel_action", "actor": actor, "action": name, "label": row["label"],
                "outcome": {"id": "cancelled", "label": label}}
    if result["status"] != "completed":
        raise EngineError("Action did not resolve")
    campaign = engine.campaign
    if "grants" in receipt:
        grants = {str(fact) for fact in receipt["grants"] if fact}
    else:
        grants = {e["payload"]["fact"] for e in result["events"]
                  if e.get("for") == "scenario" and e.get("id") == "learn"}
        if grants - {f.id for f in campaign.facts}:
            raise EngineError("Missing scenario fact")
    outputs = result.get("outputs") if isinstance(result.get("outputs"), dict) else {}
    success = outputs.get("success")
    shown = core_bridge.split_outputs(session.get("document") or engine.procedure_doc, name, outputs)
    public = {"kind": "kernel_action", "action": name, "actor": actor, "label": row["label"],
              "roll": (receipt.get("exploded_total", _numeric_total(drawn[0][1]))
                       if drawn and shown["dice"] else None),
              **_told(shown["table"])}
    if resolution.get("id") in ("success", "failure", "resolved"):
        public["outcome"] = {"id": resolution["id"], "label": resolution.get("label") or "Resolved"}
        if "hit" in resolution:
            public["hit"] = resolution["hit"]
    elif isinstance(success, bool):
        public.update(hit=success, outcome={"id": "success" if success else "failure",
                                           "label": "Success" if success else "Failure"})
    if not public.get("outcome"):
        public["outcome"] = {"id": "resolved", "label": "Resolved"}
    says = _said(result.get("events"))
    if says:
        public["says"] = says
    # Apply the rule, knowledge edges, objectives and logs in one store write.
    previous = deepcopy(campaign.__dict__)
    persist = engine.persist
    try:
        engine.persist = False
        campaign.procedure_state = state
        _keep_journey(engine, state, receipt)
        _keep_sheets(engine, state, row["label"])
        member = campaign.entities[actor]
        learned = [fid for fid in sorted(grants) if engine._impart_fact_id(member, fid)]
        if learned:
            engine._on_facts_learned(member, learned)
        for sides, faces in drawn:
            campaign.roll_log.append(RollRecord(new_id("r"), campaign.id, now(), actor,
                                                f"{len(faces)}d{sides}", _numeric_total(faces), faces,
                                                purpose=row["label"], outcome=public.get("outcome", {}).get("id")))
        campaign.event_log.append(EventRecord(new_id("ev"), campaign.id, now(), "kernel_action", dict(public)))
        engine.persist = persist
        engine._save()
    except Exception:
        campaign.__dict__.update(previous)
        raise
    finally:
        engine.persist = persist
    mine = shown["actor"]
    # Only the caller gets this part. The log, the receipt and the transcript do not.
    return {**public, "own": _told({**shown["table"], **mine})} if mine else public
