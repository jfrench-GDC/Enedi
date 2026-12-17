"""Compile a rule book into a version-1 procedure document.

A blank book compiles. Prose does not. A stored ``runs`` badge is not proof
that anything can run: Runs is set only when a supported path exists, or a
definition is consumed by one. A call or binding that names a step or
procedure which is not there blocks publication of the entry that needs it.
The diagnostic names the missing id and the field that references it. That
repair is identified and is not applied.

The host that executes a published document is separate. This module only
builds the document the save path can hand to that host, and only from
operations the procedure runner already evaluates.
"""

from __future__ import annotations

import copy
import re

from . import procedures
from .book import CHAPTER_IDS, KINDS
from .page_checks import NEEDS_CONSUMER, PROSE_COST, coverage_messages
from .rulings import CATALOG


REVISION = "book-plan"
_CATALOG_OWNERS = {str(section.get("id") or "") for section in CATALOG}
_SLUG = re.compile(r"[^a-z0-9]+")
_EXECUTION_ROLES = {"procedure", "adjudication", "resolution", "clock", "card", "ailment", "table"}
_WRITER_ROLES = {"stats", "track", "clock", "card", "ailment", "resolution", "table", "procedure"}


def compile(book, *, revision: str = REVISION) -> dict:
    """A version-1 plan for ``book``.

    ``document`` is the procedure document. It may contain no procedures.
    ``complete`` is true only when that document diagnoses clean and a
    supported path runs. ``runs`` on the plan is that same fact. ``runs`` on
    an entry is never copied from the book.
    """
    rows = _rows(book)
    records = [_prepare(chapter, raw) for chapter, raw in rows]
    _claim_ids(records)
    owners = _resource_owners(records)
    for record in records:
        _link(record, records, owners)
    _block_broken_links(records)
    document = _document(records, owners, revision)
    _mark_runs(records, document)
    problems = procedures.diagnose(document) if document.get("procedures") else []
    if problems:
        for item in problems:
            item = dict(item)
            item.setdefault("severity", "error")
            for record in records:
                if record["execution"] and record["published"]:
                    record["diagnostics"].append(item)
                    record["published"] = False
                    record["runs"] = False
                    record["grants_action"] = False
        document = _document(
            [record for record in records if record["published"] or record["resources"] or record["tracks"]],
            owners,
            revision,
        )
        # A document that cannot be checked does not run. Drop procedures
        # rather than publish a plan the runner would refuse.
        if procedures.diagnose(document):
            document["procedures"] = []
            document.pop("presents", None)
            for record in records:
                record["published"] = False
                record["runs"] = False
                record["grants_action"] = False
    entries = [_report(record) for record in records]
    diagnostics = [item for entry in entries for item in entry["diagnostics"]]
    running = any(entry["runs"] and entry["role"] in _EXECUTION_ROLES for entry in entries)
    complete = bool(document.get("procedures")) and not procedures.diagnose(document) and running
    if not complete:
        for entry in entries:
            if entry["role"] in _EXECUTION_ROLES:
                entry["runs"] = False
                entry["grants_action"] = False
        running = False
        # Definitions stay unpublished as runners when nothing executable remains.
        if not document.get("procedures"):
            for entry in entries:
                if entry["role"] not in _EXECUTION_ROLES:
                    entry["runs"] = False
    return {
        "version": procedures.VERSION,
        "revision": revision,
        "document": document,
        "entries": entries,
        "diagnostics": diagnostics,
        "complete": complete,
        "runs": complete and running,
    }


def _rows(book) -> list[tuple[str, dict]]:
    if not isinstance(book, dict):
        return []
    found = []
    chapters = [chapter for chapter in CHAPTER_IDS if chapter in book]
    chapters += [chapter for chapter in book if chapter not in chapters]
    for chapter in chapters:
        rows = book.get(chapter)
        if not isinstance(rows, list):
            continue
        for raw in rows:
            if isinstance(raw, dict):
                found.append((str(chapter), raw))
    return found


def _prepare(chapter: str, raw: dict) -> dict:
    kind = raw.get("kind") if raw.get("kind") in KINDS else ""
    record = {
        "id": str(raw.get("id") or "").strip(),
        "kind": kind,
        "chapter": chapter,
        "role": "guidance",
        "title": str(raw.get("title") or "").strip(),
        "text": str(raw.get("text") or ""),
        "stored_runs": bool(raw.get("runs")),
        "diagnostics": [],
        "requires": [],
        "resources": [],
        "tracks": [],
        "procedure": None,
        "procedures": [],
        "execution": False,
        "published": False,
        "runs": False,
        "grants_action": False,
        "consumes": set(),
        "extra": {},
        "blocked": False,
    }
    if not kind:
        _error(record, "book", "an entry needs a kind")
        return record
    if kind == "rule":
        _prepare_rule(record, raw)
    elif kind == "resolution":
        _prepare_resolution(record, raw)
    elif kind == "stats":
        _prepare_stats(record, raw)
    elif kind == "track":
        _prepare_track(record, raw)
    elif kind == "clock":
        _prepare_clock(record, raw)
    elif kind == "card":
        _prepare_card(record, raw)
    elif kind == "table":
        _prepare_table(record, raw)
    elif kind == "bound":
        _prepare_bound(record, raw)
    if record["stored_runs"] and not record["execution"]:
        _warn(record, record["id"] or kind, "a stored runs badge is not proof")
    return record


def _prepare_rule(record: dict, raw: dict) -> None:
    procedure = raw.get("procedure")
    adjudication = raw.get("adjudication")
    if isinstance(procedure, dict):
        steps = _steps(record, procedure.get("steps"), f"rule.{record['id'] or 'rule'}")
        if steps is None:
            record["role"] = "procedure"
            return
        proc = procedures.construct(
            record["id"] or "rule",
            record["title"] or record["id"] or "Rule",
            steps,
            inputs=procedure.get("inputs") if isinstance(procedure.get("inputs"), list) else None,
            outputs=procedure.get("outputs") if isinstance(procedure.get("outputs"), list) else None,
            cost=procedure.get("cost") if isinstance(procedure.get("cost"), list) else None,
            reads=procedure.get("reads") if isinstance(procedure.get("reads"), list) else None,
            available=procedure.get("available"),
            actor=procedure.get("actor") if isinstance(procedure.get("actor"), str) else "self",
        )
        record["procedure"] = proc
        record["procedures"] = [proc]
        record["role"] = "procedure"
        record["execution"] = True
        record["grants_action"] = procedure.get("player_action", True) is True
        if "player_action" in procedure:
            proc["player_action"] = record["grants_action"]
        if procedure.get("visibility", "public") != "public":
            proc["visibility"] = procedure["visibility"]
            record["grants_action"] = False
        record["requires"].extend(_call_sites(steps, f"{record['id']}.procedure.steps"))
        if isinstance(raw.get("zones"), list):
            record["extra"]["zones"] = copy.deepcopy(raw["zones"])
        return
    if isinstance(procedure, str):
        _error(record, record["id"] or "rule", "source text cannot grant an action")
        record["role"] = "guidance"
        return
    if isinstance(adjudication, dict):
        resolution = str(adjudication.get("resolution") or "").strip()
        record["role"] = "adjudication"
        record["extra"]["adjudication"] = {
            "resolution": resolution,
            "action": str(adjudication.get("action") or "").strip(),
        }
        if not resolution:
            _error(record, record["id"] or "rule", "a typed adjudication names a resolution")
            return
        _require(record, resolution, f"{record['id']}.adjudication.resolution")
        record["grants_action"] = True
        return
    if adjudication is not None:
        _error(record, record["id"] or "rule", "an adjudication is typed")
    # Title and text are guidance. They are not steps and they grant nothing.
    record["role"] = "guidance"
    record["grants_action"] = False
    record["execution"] = False


def _prepare_resolution(record: dict, raw: dict) -> None:
    record["role"] = "resolution"
    dice = raw.get("dice")
    record["extra"]["dice"] = copy.deepcopy(dice) if isinstance(dice, (dict, str)) else dice
    record["extra"]["shape"] = raw.get("shape") if isinstance(raw.get("shape"), str) else ""
    if isinstance(dice, str):
        shown = " ".join(dice.split())
        _error(
            record,
            f"{record['id']}.dice",
            f"ambiguous dice string kept: {shown!r}",
        )
        return
    if not isinstance(dice, dict):
        _error(record, f"{record['id']}.dice", "dice is a die, a count, and a rating")
        return
    die = _whole(dice.get("die"))
    count = _whole(dice.get("count"))
    if die is None or count is None or "rating" not in dice:
        _error(record, f"{record['id']}.dice", "dice is a die, a count, and a rating")
        return
    if isinstance(dice.get("die"), str) or isinstance(dice.get("count"), str):
        _error(record, f"{record['id']}.dice", "ambiguous dice string kept")
        return
    if die < 2 or die > 1000 or count < 1 or count > 40:
        _error(record, f"{record['id']}.dice", "the die and the count are out of range")
        return
    rating = dice.get("rating")
    if not (_whole(rating) is not None or isinstance(rating, str) and rating.strip()):
        _error(record, f"{record['id']}.rating", "a rating is a number or a stat")
        return
    target = raw.get("target")
    if _whole(target) is None and not (isinstance(target, dict) and target.get("ref")) and not (
        isinstance(target, str) and target.strip()
    ):
        _error(record, f"{record['id']}.target", "a resolution names its target")
        return
    bands = raw.get("bands") if isinstance(raw.get("bands"), list) else []
    cleaned = []
    for index, band in enumerate(bands):
        if not isinstance(band, dict):
            _error(record, f"{record['id']}.bands.{index}", "a band is a range with a consumer")
            continue
        low = _whole(band.get("min"))
        high = _whole(band.get("max"))
        consumer = str(band.get("consumer") or "").strip()
        name = str(band.get("name") or f"band-{index + 1}").strip()
        if low is None or high is None:
            _error(record, f"{record['id']}.bands.{name}", "a band covers a numeric range")
            continue
        if not consumer:
            _error(record, f"{record['id']}.bands.{name}", NEEDS_CONSUMER)
            continue
        cleaned.append({"name": name, "min": low, "max": high, "consumer": consumer})
        _require(record, consumer, f"{record['id']}.bands.{name}.consumer")
    if not cleaned:
        _error(record, f"{record['id']}.bands", "a resolution needs outcome bands")
        return
    record["extra"].update(die=die, count=count, rating=rating, target=target, bands=cleaned)
    if isinstance(rating, str):
        _require(record, rating.strip(), f"{record['id']}.rating")
    record["execution"] = True
    record["grants_action"] = True


def _prepare_stats(record: dict, raw: dict) -> None:
    record["role"] = "stats"
    fields = raw.get("fields") if isinstance(raw.get("fields"), list) else None
    if fields is None:
        names = raw.get("names") if isinstance(raw.get("names"), list) else []
        record["extra"]["names"] = [str(name) for name in names]
        record["extra"]["rating"] = raw.get("rating") if isinstance(raw.get("rating"), str) else ""
        if names or record["extra"]["rating"]:
            _warn(record, record["id"], "legacy stats are kept and are not typed fields")
        else:
            _error(record, record["id"], "stats need typed fields")
        return
    kept = []
    for index, field in enumerate(fields):
        if not isinstance(field, dict):
            _error(record, f"{record['id']}.fields.{index}", "a stat field is typed")
            continue
        name = str(field.get("name") or "").strip()
        ident = _slug(name)
        owner = str(field.get("owner") or "").strip()
        kind = str(field.get("type") or "").strip()
        default = _whole(field.get("default"))
        low = _whole(field.get("min"))
        high = _whole(field.get("max"))
        readers = field.get("readers") if isinstance(field.get("readers"), list) else []
        readers = [str(reader).strip() for reader in readers if str(reader).strip()]
        path = f"{record['id']}.{ident or index}"
        if not ident:
            _error(record, path, "a stat field needs a name")
            continue
        if kind != "number":
            _error(record, path, "a published stat is a number")
            continue
        if owner not in procedures.OWNERS:
            _error(record, path, "a stat names its owner")
            continue
        if default is None or low is None or high is None:
            _error(record, path, "a stat has a default and constraints")
            continue
        if low > high or default < low or default > high:
            _error(record, path, "the default does not fit the constraints")
            continue
        kept.append({
            "name": name,
            "id": ident,
            "type": "number",
            "owner": owner,
            "default": default,
            "min": low,
            "max": high,
            "readers": readers,
        })
        for reader in readers:
            _require(record, reader, f"{path}.readers")
        record["resources"].append({
            "id": ident,
            "label": name[:80] or ident,
            "min": low,
            "max": high,
            "initial": default,
            "owner": owner,
        })
    record["extra"]["fields"] = kept
    if not kept:
        _error(record, record["id"], "stats need typed fields")


def _prepare_track(record: dict, raw: dict) -> None:
    record["role"] = "track"
    low = _whole(raw.get("min"))
    high = _whole(raw.get("max"))
    if high is None:
        high = _whole(raw.get("size"))
    initial = _whole(raw.get("initial"))
    changes = raw.get("changes") if isinstance(raw.get("changes"), list) else None
    threshold = raw.get("threshold") if isinstance(raw.get("threshold"), dict) else None
    if high is None or initial is None or changes is None or threshold is None:
        if _whole(raw.get("size")) is not None and "initial" not in raw:
            _warn(record, record["id"], "legacy track bound kept; it has no initial value, authorised change, or threshold")
        else:
            _error(record, record["id"], "a track needs a bound, an initial value, authorised changes, and a threshold")
        return
    if low is None:
        low = 0
    subscribe = str(threshold.get("subscribe") or "").strip()
    at = _whole(threshold.get("at"))
    named = [str(item).strip() for item in changes if str(item).strip()]
    if at is None or not subscribe or not named:
        _error(record, record["id"], "a track subscribes a threshold and names who may change it")
        return
    if low > high or initial < low or initial > high or at < low or at > high:
        _error(record, record["id"], "the track values do not fit the bound")
        return
    record["tracks"].append({
        "id": record["id"],
        "label": record["title"] or record["id"],
        "min": low,
        "max": high,
        "initial": initial,
    })
    for name in named:
        _require(record, name, f"{record['id']}.changes")
    _require(record, subscribe, f"{record['id']}.threshold.subscribe")
    record["extra"]["threshold"] = {"at": at, "subscribe": subscribe}
    record["extra"]["changes"] = named
    record["consumes"].update(named)
    record["consumes"].add(subscribe)


def _prepare_clock(record: dict, raw: dict) -> None:
    record["role"] = "clock"
    segments = _whole(raw.get("segments"))
    if segments is None:
        segments = _whole(raw.get("size"))
    tick = str(raw.get("tick") or "").strip()
    scope = str(raw.get("scope") or "").strip()
    completion = str(raw.get("completion") or "").strip()
    if raw.get("do") and not tick and not completion:
        _warn(record, record["id"], "a legacy clock verb is not a tick source")
    if segments is None or not tick or not scope or not completion:
        _error(record, record["id"], "a clock needs segments, a tick source, a scope, and a completion event")
        return
    if segments < 2 or segments > 24:
        _error(record, record["id"], "clock segments are between 2 and 24")
        return
    if scope not in procedures.SCOPES:
        _error(record, record["id"], "unknown clock scope")
        return
    record["extra"].update(segments=segments, tick=tick, scope=scope, completion=completion)
    _require(record, tick, f"{record['id']}.tick")
    record["tracks"].append({
        "id": record["id"],
        "label": record["title"] or record["id"],
        "min": 0,
        "max": segments,
        "initial": 0,
    })
    record["execution"] = True
    record["procedure"] = procedures.construct(
        record["id"],
        record["title"] or record["id"],
        [
            {"op": "advance", "track": record["id"], "amount": 1, "scope": scope, "source": record["id"]},
            {
                "op": "branch",
                "source": record["id"],
                "when": {"calc": "gte", "of": [{"ref": f"track.{record['id']}"}, {"lit": segments}]},
                "then": [{"op": "emit", "event": completion, "for": "narrative", "source": record["id"]}],
            },
        ],
    )
    record["procedures"] = [record["procedure"]]


def _prepare_card(record: dict, raw: dict) -> None:
    card_type = str(raw.get("type") or "").strip()
    record["role"] = "ailment" if card_type.lower() == "ailment" else "card"
    record["extra"]["type"] = card_type
    record["extra"]["cure"] = str(raw.get("cure") or "")
    plays = raw.get("plays") if isinstance(raw.get("plays"), list) else []
    abilities = []
    procedures_out = []
    for index, play in enumerate(plays):
        if not isinstance(play, dict):
            _error(record, f"{record['id']}.plays.{index}", "a play is an ability")
            continue
        ability, proc, needs = _ability(record, play, index)
        abilities.append(ability)
        if proc is not None:
            procedures_out.append(proc)
            record["execution"] = True
            record["grants_action"] = True
        record["requires"].extend(needs)
    record["extra"]["abilities"] = abilities
    record["procedures"] = procedures_out
    if not plays and record["role"] == "ailment":
        # An ailment with no play is still a card. Nothing here evaluates prose.
        record["execution"] = False


def _ability(record: dict, play: dict, index: int) -> tuple[dict, dict | None, list]:
    name = str(play.get("name") or f"Play {index + 1}").strip()
    ident = _slug(f"{record['id']}-{name}") or f"{record['id'] or 'card'}-play-{index + 1}"
    timing = str(play.get("timing") or "").strip()
    target = str(play.get("target") or "").strip()
    effect = play.get("effect")
    cost = play.get("cost")
    ability = {"id": ident, "name": name, "timing": timing, "target": target}
    zone = str(play.get("zone") or "").strip()
    if zone:
        ability["zone"] = zone
    needs: list[tuple[str, str]] = []
    if isinstance(cost, dict):
        resource = str(cost.get("resource") or "").strip()
        amount = _whole(cost.get("amount"))
        ability["cost"] = {"resource": resource, "amount": amount}
        if resource:
            needs.append((resource, f"{ident}.cost.resource"))
        if not resource or amount is None or amount < 1:
            _error(record, ident, "a cost is a resource and a positive amount")
            return ability, None, needs
    elif isinstance(cost, str) and cost.strip():
        ability["legacy_cost"] = " ".join(cost.split())
        _error(record, ident, PROSE_COST)
        return ability, None, needs
    else:
        _error(record, ident, "a play names its cost")
        return ability, None, needs
    if not timing:
        _error(record, ident, "a play names its timing")
        return ability, None, needs
    if target not in procedures.TARGETS:
        _error(record, ident, "a play names its target")
        return ability, None, needs
    if isinstance(effect, str):
        ability["legacy_effect"] = effect.strip()
        _error(record, ident, "a prose effect is not an evaluator")
        return ability, None, needs
    if not isinstance(effect, dict):
        _error(record, ident, "an effect is operation, target, amount, and parameters")
        return ability, None, needs
    operation = str(effect.get("operation") or "").strip()
    effect_target = str(effect.get("target") or "").strip()
    amount = _whole(effect.get("amount"))
    parameters = effect.get("parameters") if isinstance(effect.get("parameters"), dict) else None
    if parameters is None and "parameters" in effect:
        _error(record, ident, "effect parameters are a map")
        return ability, None, needs
    versioned = {
        "operation": operation,
        "target": effect_target,
        "amount": amount,
        "parameters": copy.deepcopy(parameters or {}),
    }
    ability["effect"] = versioned
    if operation not in procedures.OPS:
        _error(record, ident, f"no evaluator for {operation or 'effect'}")
        return ability, None, needs
    if amount is None or not effect_target:
        _error(record, ident, "an effect names a target and an amount")
        return ability, None, needs
    step = _effect_step(operation, effect_target, amount, versioned["parameters"], ident)
    if step is None:
        _error(record, ident, f"no book binding for {operation}")
        return ability, None, needs
    if step.get("resource"):
        needs.append((str(step["resource"]), f"{ident}.effect.target"))
    if step.get("track"):
        needs.append((str(step["track"]), f"{ident}.effect.target"))
    proc = procedures.construct(
        ident,
        name,
        [
            {"op": "target", "who": target, "as": "mark", "source": record["id"]},
            step,
        ],
        cost=[{"resource": ability["cost"]["resource"], "amount": ability["cost"]["amount"]}],
    )
    proc["when"] = timing
    return ability, proc, needs


def _effect_step(operation: str, target: str, amount: int, parameters: dict, source: str) -> dict | None:
    if operation == "adjust":
        step = {"op": "adjust", "amount": {"lit": amount}, "source": source}
        if parameters.get("track"):
            step["track"] = target
        else:
            step["resource"] = target
        return step
    if operation == "set":
        return {
            "op": "set", "name": _slug(target) or target, "type": "number",
            "value": {"lit": amount}, "source": source,
        }
    if operation == "advance":
        return {"op": "advance", "track": target, "amount": amount, "source": source}
    if operation == "emit":
        return {"op": "emit", "event": target, "for": "narrative", "source": source}
    if operation == "condition":
        return {"op": "condition", "id": target, "target": "self", "source": source}
    return None


def _prepare_table(record: dict, raw: dict) -> None:
    record["role"] = "table"
    incoming = raw.get("input") if isinstance(raw.get("input"), dict) else None
    rows = raw.get("rows") if isinstance(raw.get("rows"), list) else []
    structured = incoming is not None or any(isinstance(row, dict) and _whole(row.get("min")) is not None for row in rows)
    die = raw.get("die")
    if isinstance(die, str) and die.strip() and not structured:
        _warn(record, f"{record['id']}.die", f"ambiguous dice string kept: {' '.join(die.split())!r}")
        record["extra"]["die"] = " ".join(die.split())
        return
    if not structured:
        _error(record, record["id"], "a table is one lookup of a typed input")
        return
    lookup = str(raw.get("lookup") or record["id"] or "").strip()
    if not lookup or isinstance(raw.get("lookup"), list):
        _error(record, record["id"], "a table has one lookup")
        return
    if not isinstance(incoming, dict) or incoming.get("type") != "number":
        _error(record, record["id"], "a table input is a number")
        return
    low = _whole(incoming.get("min"))
    high = _whole(incoming.get("max"))
    if low is None or high is None or low > high:
        _error(record, record["id"], "a table input names its coverage")
        return
    if low != 1 or high < 2:
        _error(record, record["id"], "this lookup covers a die from 1")
        return
    cleaned = []
    seen_results = set()
    for index, row in enumerate(rows):
        if not isinstance(row, dict):
            _error(record, f"{record['id']}.rows.{index}", "one row per result")
            continue
        start = _whole(row.get("min"))
        end = _whole(row.get("max"))
        result = str(row.get("result") or row.get("name") or "").strip()
        output = row.get("output")
        output_id = output.strip() if isinstance(output, str) else ""
        if isinstance(output, dict) and output.get("ref"):
            output_id = str(output.get("ref") or "").strip()
        path = f"{record['id']}.rows.{result or index}"
        if not result:
            _error(record, path, "one row per result")
            continue
        if result in seen_results:
            _error(record, path, f"one row per result {result}")
            continue
        seen_results.add(result)
        if start is None or end is None:
            _error(record, path, "a row covers a numeric range")
            continue
        if not output_id:
            _error(record, path, "a row binds an output")
            continue
        cleaned.append({"result": result, "min": start, "max": end, "output": output_id})
        _require(record, output_id, f"{path}.output")
    _coverage_errors(record, cleaned, low, high, record["id"])
    if record["diagnostics"] and any(item["severity"] == "error" for item in record["diagnostics"]):
        record["extra"]["rows"] = cleaned
        return
    roll = _slug(lookup) or "face"
    steps = [{
        "op": "roll", "as": roll, "count": {"lit": 1}, "sides": high,
        "mode": "sum", "source": record["id"],
    }]
    for row in cleaned:
        steps.append({
            "op": "branch",
            "source": record["id"],
            "when": {"all": [
                {"calc": "gte", "of": [{"read": roll, "reading": "sum"}, {"lit": row["min"]}]},
                {"calc": "lte", "of": [{"read": roll, "reading": "sum"}, {"lit": row["max"]}]},
            ]},
            "then": [{
                "op": "set",
                "name": "result",
                "type": "entity",
                "value": {"lit": row["output"], "type": "entity"},
                "source": record["id"],
            }],
        })
    record["procedure"] = procedures.construct(
        record["id"],
        record["title"] or record["id"],
        steps,
        outputs=[{"name": "result", "type": "entity"}],
    )
    record["procedures"] = [record["procedure"]]
    record["execution"] = True
    record["extra"]["rows"] = cleaned
    record["extra"]["input"] = {"type": "number", "min": low, "max": high}
    record["extra"]["lookup"] = lookup


def _prepare_bound(record: dict, raw: dict) -> None:
    record["role"] = "view"
    section = str(raw.get("section") or "").strip()
    record["extra"]["section"] = section
    if not section:
        _error(record, record["id"] or "bound", "a bound view names its owner")
        return
    if record["id"] != section:
        _error(record, record["id"] or section, "a bound view uses the owner's id")
        return
    _require(record, section, f"{record['id']}.section")


def _link(record: dict, records: list[dict], owners: dict[str, str]) -> None:
    if record["role"] == "view":
        section = record["extra"].get("section") or ""
        if record["id"] != section:
            return
        writer = _writer(records, section, ignore=record)
        if writer is None and section not in _CATALOG_OWNERS:
            _broken_link(record, f"{record['id']}.section", section)
        elif writer is not None and writer["id"] == record["id"]:
            # Same id as the writer already in the book. This entry adds nothing.
            record["extra"]["owner"] = writer["id"]
        else:
            record["extra"]["owner"] = section
        # A view never contributes a resource or a procedure.
        record["resources"] = []
        record["tracks"] = []
        record["procedures"] = []
        record["procedure"] = None
        record["execution"] = False
        record["requires"] = []
        return
    rewritten = []
    for dep, field in record["requires"]:
        if dep in owners and owners[dep] != record["id"]:
            rewritten.append((owners[dep], field))
        else:
            rewritten.append((dep, field))
    record["requires"] = list(dict.fromkeys(rewritten))
    if record["role"] == "resolution" and record["execution"] and not record["diagnostics"]:
        _finish_resolution(record, records, owners)


def _finish_resolution(record: dict, records: list[dict], owners: dict[str, str]) -> None:
    die = record["extra"]["die"]
    count = record["extra"]["count"]
    rating = record["extra"]["rating"]
    if isinstance(rating, str):
        owner = owners.get(rating.strip())
        field = _field(records, owner, rating.strip()) if owner else None
        if field is None:
            _broken_link(record, f"{record['id']}.rating", rating.strip())
            record["execution"] = False
            record["procedures"] = []
            return
        low = count + field["min"]
        high = die * count + field["max"]
        modifier = {"label": field["name"], "value": {"ref": f"resource.{field['id']}"}, "source": field["id"]}
    else:
        low = count + int(rating)
        high = die * count + int(rating)
        modifier = {"label": "rating", "value": {"lit": int(rating)}, "source": record["id"]} if rating else None
    _coverage_errors(record, record["extra"]["bands"], low, high, record["id"])
    if any(item["severity"] == "error" for item in record["diagnostics"]):
        record["execution"] = False
        record["procedures"] = []
        return
    target = record["extra"]["target"]
    if _whole(target) is not None:
        against = {"lit": int(target)}
    elif isinstance(target, dict) and target.get("ref"):
        against = {"ref": str(target["ref"])}
    else:
        against = {"ref": f"resource.{_slug(str(target))}"}
    roll = _slug(record["id"]) or "roll"
    step = {
        "op": "roll",
        "as": roll,
        "count": {"lit": count},
        "sides": die,
        "mode": "sum",
        "against": against,
        "source": record["id"],
    }
    if modifier is not None:
        step["modifiers"] = [modifier]
    steps = [step, {"op": "set", "name": "success", "type": "boolean",
                    "value": {"calc": "lte" if record["extra"]["shape"] == "under" else "gte", "of": [
                        {"read": roll, "reading": "margin"}, {"lit": 0}]}}]
    for band in record["extra"]["bands"]:
        steps.append({
            "op": "branch",
            "source": record["id"],
            "when": {"all": [
                {"calc": "gte", "of": [{"read": roll, "reading": "successes"}, {"lit": band["min"]}]},
                {"calc": "lte", "of": [{"read": roll, "reading": "successes"}, {"lit": band["max"]}]},
            ]},
            "then": [{"op": "call", "procedure": band["consumer"], "max_depth": 4, "source": record["id"]}],
        })
    record["procedure"] = procedures.construct(record["id"], record["title"] or record["id"], steps,
                                                outputs=[{"name": "success", "type": "boolean"}])
    record["procedures"] = [record["procedure"]]


def _coverage_errors(record: dict, rows: list[dict], low: int, high: int, path: str) -> None:
    for suffix, message in coverage_messages(rows, low, high):
        _error(record, f"{path}{suffix}", message)


def _block_broken_links(records: list[dict]) -> None:
    changed = True
    while changed:
        changed = False
        blocked = {record["id"] for record in records if _broken(record)}
        owners = {
            proc["id"]: record["id"]
            for record in records
            if not _broken(record)
            for proc in record["procedures"]
            if isinstance(proc, dict)
        }
        for record in records:
            if _broken(record):
                continue
            for dep, field in record["requires"]:
                if _available(dep, records, blocked, owners):
                    continue
                _broken_link(record, field, dep)
                record["blocked"] = True
                record["execution"] = False
                record["procedures"] = []
                record["procedure"] = None
                record["grants_action"] = False
                changed = True
                break


def _available(dep: str, records: list[dict], blocked: set[str], owners: dict[str, str]) -> bool:
    """A dependency is a real step, not a prose entry that happens to share its name."""
    if dep in blocked:
        return False
    for record in records:
        if record["id"] != dep or record["role"] == "view":
            continue
        if _broken(record) or record["role"] == "guidance":
            return False
        return True
    owner = owners.get(dep)
    return owner is not None and owner not in blocked


def _document(records: list[dict], owners: dict[str, str], revision: str) -> dict:
    procedures_out = []
    resources = []
    tracks = []
    seen_proc = set()
    seen_res = set()
    seen_track = set()
    zones = []
    seen_zone = set()
    actions = []
    for record in records:
        if _broken(record):
            record["published"] = False
            continue
        include = record["role"] != "view" and (record["procedures"] or record["resources"] or record["tracks"])
        if record["role"] == "guidance":
            include = False
        if record["role"] == "adjudication":
            include = True
        record["published"] = bool(include) or (record["role"] == "view" and not _broken(record))
        if record["role"] == "view":
            continue
        for proc in record["procedures"]:
            if proc["id"] in seen_proc:
                continue
            seen_proc.add(proc["id"])
            procedures_out.append(proc)
            if record["grants_action"]:
                actions.append(proc["id"])
        for resource in record["resources"]:
            if resource["id"] in seen_res:
                continue
            seen_res.add(resource["id"])
            resources.append(resource)
        for track in record["tracks"]:
            if track["id"] in seen_track:
                continue
            seen_track.add(track["id"])
            tracks.append(track)
        for zone in record["extra"].get("zones") or []:
            if not isinstance(zone, dict) or not zone.get("id") or zone["id"] in seen_zone:
                continue
            seen_zone.add(zone["id"])
            zones.append(zone)
    # A called outcome must not be offered separately for free.
    called = {name for proc in procedures_out for name in _calls(proc["steps"])}
    for proc in procedures_out:
        if proc["id"] in actions and proc["id"] in called and not proc.get("player_action"):
            actions.remove(proc["id"])
        if proc["id"] in actions:
            proc["player_action"] = True
    # A definition that failed to publish must not leave a dangling resource.
    live = {record["id"] for record in records if record["published"]}
    resources = [resource for resource in resources if owners.get(resource["id"]) in live or resource["id"] in live]
    present = {"kit_action": actions} if actions else None
    return procedures.document(
        procedures_out,
        revision=revision,
        resources=resources or None,
        tracks=tracks or None,
        zones=zones or None,
        presents=present,
    )


def _mark_runs(records: list[dict], document: dict) -> None:
    consumed_resources, consumed_tracks = set(), set()
    for proc in document.get("procedures") or []:
        resources, tracks = _consumed(proc)
        consumed_resources |= resources
        consumed_tracks |= tracks
    published_ids = {proc["id"] for proc in document.get("procedures") or []}
    consumed_entries = set()
    for record in records:
        if record["role"] != "table":
            continue
        if any(proc["id"] in published_ids for proc in record["procedures"]):
            consumed_entries.update(row["output"] for row in record["extra"].get("rows") or [])
    for record in records:
        record["runs"] = False
        if record["role"] == "guidance" or record["role"] == "view" or _broken(record):
            record["grants_action"] = False
            continue
        if record["role"] == "adjudication":
            resolution = (record["extra"].get("adjudication") or {}).get("resolution")
            record["grants_action"] = bool(resolution) and resolution in published_ids and record["published"]
            record["runs"] = record["grants_action"]
            continue
        owns_procedure = any(proc["id"] in published_ids for proc in record["procedures"])
        if owns_procedure and record["execution"]:
            record["grants_action"] = any(p.get("player_action") is True for p in record["procedures"])
            record["runs"] = True
            continue
        resource_ids = {resource["id"] for resource in record["resources"]}
        track_ids = {track["id"] for track in record["tracks"]}
        declared = record["consumes"] & published_ids
        if resource_ids & consumed_resources or track_ids & consumed_tracks or declared or record["id"] in consumed_entries:
            record["runs"] = True
        else:
            record["runs"] = False
            record["grants_action"] = False


def reading(compiled: dict) -> dict:
    """Prose for the book, written from the plan. It is not compiled back in."""
    document = compiled.get("document") if isinstance(compiled, dict) else None
    procedures = []
    values = []
    if isinstance(document, dict) and document.get("version") == 2:
        behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
        procedures = behaviour.get("procedures") or []
        values = document.get("values") or []
    elif isinstance(compiled, dict):
        plan = compiled.get("plan") if isinstance(compiled.get("plan"), dict) else {}
        body = plan.get("document") if isinstance(plan.get("document"), dict) else {}
        procedures = body.get("procedures") or []
    entries = []
    seen = set()
    for proc in procedures:
        if not isinstance(proc, dict) or not proc.get("id"):
            continue
        ident = str(proc["id"])
        if ident in seen:
            continue
        seen.add(ident)
        label = str(proc.get("label") or ident)
        text = label + "."
        entries.append({
            "id": ident,
            "kind": "rule",
            "title": label,
            "text": text,
            "generated": text,
            "owner": f"procedures.{ident}",
            "link": f"procedures.{ident}",
            "rule": _procedure_digest(proc),
            "stale": False,
        })
    for value in values:
        if not isinstance(value, dict) or not value.get("id"):
            continue
        ident = str(value["id"])
        if ident in seen:
            continue
        seen.add(ident)
        text = f"{ident} starts at {value.get('initial')}."
        entries.append({
            "id": ident,
            "kind": "value",
            "title": ident,
            "text": text,
            "generated": text,
            "owner": f"rules.{ident}",
            "link": f"rules.{ident}",
            "rule": _procedure_digest(value),
            "stale": False,
        })
    sources = compiled.get("sources") if isinstance(compiled, dict) and isinstance(compiled.get("sources"), dict) else {}
    for ident, owner in sources.items():
        ident = str(ident)
        if not ident or ident in seen:
            continue
        seen.add(ident)
        owner = str(owner)
        text = f"{ident} is read from {owner}."
        entries.append({
            "id": ident,
            "kind": "source",
            "title": ident,
            "text": text,
            "generated": text,
            "owner": owner,
            "link": owner,
            "rule": owner,
            "stale": False,
        })
    return {"reading": entries}


def keep_advice(sections: dict, notes) -> dict:
    """Keep an author's sentence. Advice is not a procedure, and a changed rule marks it stale."""
    rows = [dict(row) for row in (sections or {}).get("reading") or []]
    by_id = {row.get("id"): row for row in rows}
    for note in notes or []:
        if not isinstance(note, dict):
            continue
        ident = str(note.get("id") or "")
        if not ident:
            continue
        text = str(note.get("text") or "")
        if ident in by_id:
            section = by_id[ident]
            section["generated"] = section.get("generated") or section.get("text") or ""
            if text:
                section["text"] = text
            remembered = str(note.get("rule") or "")
            section["stale"] = bool(remembered) and remembered != str(section.get("rule") or "")
            continue
        rows.append({
            "id": ident,
            "kind": "advice",
            "title": str(note.get("title") or "Advice"),
            "text": text,
            "generated": "",
            "owner": "",
            "link": "",
            "compiled": False,
            "stale": False,
        })
    return {"reading": rows}


def freshness(before: dict, after: dict) -> list:
    """Keep the author's sentence. Flag it when the procedure it describes changed."""
    prior = {entry.get("id"): entry for entry in before.get("entries") or []}
    stale = []
    for entry in after.get("entries") or []:
        old = prior.get(entry.get("id"))
        entry["stale"] = bool(old) and old.get("procedure_digest") != entry.get("procedure_digest")
        if entry["stale"]:
            stale.append(entry["id"])
    return stale


def _procedure_digest(procedure: dict) -> str:
    import hashlib
    import json
    raw = json.dumps(procedure, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(raw.encode("ascii")).hexdigest()


def _report(record: dict) -> dict:
    entry = {
        "id": record["id"],
        "kind": record["kind"],
        "chapter": record["chapter"],
        "role": record["role"],
        "runs": bool(record["runs"]),
        "grants_action": bool(record["grants_action"] and record["runs"]),
        "published": bool(record["published"] and not _broken(record)),
        "diagnostics": list(record["diagnostics"]),
        "text": record["text"],
    }
    if record.get("procedure"):
        entry["procedure_digest"] = _procedure_digest(record["procedure"])
    for key in ("dice", "fields", "abilities", "type", "cure", "input", "lookup", "rows", "section", "owner"):
        if key in record["extra"]:
            entry[key] = record["extra"][key]
    if record["role"] == "guidance":
        entry["text"] = record["text"]
        entry["grants_action"] = False
        entry["runs"] = False
    return entry


def _resource_owners(records: list[dict]) -> dict[str, str]:
    owners = {}
    for record in records:
        if _broken(record):
            continue
        for resource in record["resources"]:
            owners.setdefault(resource["id"], record["id"])
        for track in record["tracks"]:
            owners.setdefault(track["id"], record["id"])
    return owners


def _claim_ids(records: list[dict]) -> None:
    seen: dict[str, dict] = {}
    for record in records:
        if not record["id"]:
            record["id"] = _slug(record["title"]) or record["kind"] or "entry"
        if record["role"] == "view":
            continue
        prior = seen.get(record["id"])
        if prior is not None:
            _error(record, record["id"], f"{record['id']} already has a writer")
            record["blocked"] = True
            continue
        seen[record["id"]] = record
    taken = {record["id"] for record in records}
    for record in records:
        kept = []
        for proc in record["procedures"]:
            ident = proc["id"]
            # The entry's own procedure keeps its id. Only a second procedure
            # (a card play) is renamed when that id is already taken.
            if ident != record["id"] and ident in taken:
                base = _slug(f"{record['id']}-{ident}") or ident
                ident = base
                number = 2
                while ident in taken:
                    ident = f"{base}-{number}"
                    number += 1
                proc["id"] = ident
            taken.add(ident)
            kept.append(proc)
        record["procedures"] = kept


def _writer(records: list[dict], ident: str, *, ignore: dict | None = None) -> dict | None:
    for record in records:
        if record is ignore or record["role"] == "view" or record["role"] == "guidance":
            continue
        if record["id"] == ident or any(resource["id"] == ident for resource in record["resources"]):
            return record
        if any(track["id"] == ident for track in record["tracks"]):
            return record
    return None


def _field(records: list[dict], owner: str | None, ident: str) -> dict | None:
    if not owner:
        return None
    for record in records:
        if record["id"] != owner:
            continue
        for field in record["extra"].get("fields") or []:
            if field["id"] == ident:
                return field
    return None


def _steps(record: dict, steps, path: str) -> list | None:
    if not isinstance(steps, list) or not steps:
        _error(record, path, "a procedure has steps")
        return None
    cleaned = []
    for index, step in enumerate(steps):
        if not isinstance(step, dict) or step.get("op") not in procedures.OPS:
            op = step.get("op") if isinstance(step, dict) else ""
            _error(record, f"{path}.{index}", f"no evaluator for {op or 'step'}")
            return None
        allowed = procedures._STEP_KEYS[step["op"]]
        cleaned.append({key: copy.deepcopy(value) for key, value in step.items() if key in allowed})
    return cleaned


def _call_sites(steps: list, prefix: str) -> list[tuple[str, str]]:
    """Each call or wait, as the missing id and the field that names it."""
    found = []
    for index, step in enumerate(steps):
        if not isinstance(step, dict):
            continue
        if step.get("op") in ("call", "wait") and step.get("procedure"):
            found.append((str(step["procedure"]), f"{prefix}.{index}.procedure"))
        for key in ("steps", "then", "else"):
            if isinstance(step.get(key), list):
                found.extend(_call_sites(step[key], f"{prefix}.{index}.{key}"))
    return found


def _calls(steps: list) -> list[str]:
    return [name for name, _field in _call_sites(steps, "steps")]


def _consumed(proc: dict) -> tuple[set[str], set[str]]:
    found: set[str] = set()
    _walk_refs(proc.get("steps"), found)
    for cost in proc.get("cost") or []:
        if isinstance(cost, dict) and cost.get("resource"):
            found.add("resource." + str(cost["resource"]))
    resources = {ref[9:] for ref in found if ref.startswith("resource.")}
    tracks = {ref[6:] for ref in found if ref.startswith("track.")}
    for step in _flat_steps(proc.get("steps") or []):
        if step.get("op") == "adjust" and step.get("resource"):
            resources.add(str(step["resource"]))
        if step.get("op") in ("adjust", "advance") and step.get("track"):
            tracks.add(str(step["track"]))
    return resources, tracks


def _flat_steps(steps: list) -> list[dict]:
    found = []
    for step in steps:
        if not isinstance(step, dict):
            continue
        found.append(step)
        for key in ("steps", "then", "else"):
            if isinstance(step.get(key), list):
                found.extend(_flat_steps(step[key]))
    return found


def _walk_refs(node, found: set[str]) -> None:
    if isinstance(node, dict):
        if isinstance(node.get("ref"), str):
            found.add(node["ref"])
        for value in node.values():
            _walk_refs(value, found)
    elif isinstance(node, list):
        for value in node:
            _walk_refs(value, found)


def _broken(record: dict) -> bool:
    return bool(record.get("blocked") or any(item["severity"] == "error" for item in record["diagnostics"]))


def _require(record: dict, missing: str, field: str) -> None:
    record["requires"].append((str(missing), field))


def _broken_link(record: dict, field: str, missing: str) -> None:
    """Refuse this entry. Name the missing id and the field that cites it.

    The repair is identified for the author. Nothing here rewrites the book.
    """
    missing = str(missing)
    record["diagnostics"].append({
        "path": field,
        "message": f"missing step {missing} referenced by {field}",
        "severity": "error",
        "repair": {"field": field, "missing": missing},
    })


def _error(record: dict, path: str, message: str) -> None:
    record["diagnostics"].append({"path": path, "message": message, "severity": "error"})


def _warn(record: dict, path: str, message: str) -> None:
    record["diagnostics"].append({"path": path, "message": message, "severity": "warning"})


def _whole(value):
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value


def _slug(value: str) -> str:
    text = _SLUG.sub("-", str(value or "").strip().lower()).strip("-")
    return text[:64]
