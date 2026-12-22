"""Host adapter for the Rust YAML and JSON content reader.

The reader keeps the fields the file already wrote. It does not fill a
missing title, copy asset bytes, or open a sibling journal file. A refusal
returns diagnostics and no document. Play still loads a scenario through
``scenario.load_scenario`` until that reader keeps every section the file
already contains.
"""

from __future__ import annotations

import json
from pathlib import Path

from .procedures import ProcedureError


def _core(name: str):
    try:
        import enedi_core
    except ImportError as exc:
        raise ProcedureError(
            "CONTENT_IMPORT_UNAVAILABLE: the Rust core is not installed"
        ) from exc
    function = getattr(enedi_core, name, None)
    if not callable(function):
        raise ProcedureError(f"CONTENT_IMPORT_UNAVAILABLE: this core has no {name}")
    return function


def _report(name: str, *args: str) -> dict:
    try:
        body = json.loads(_core(name)(*args))
    except ValueError as exc:
        raise ProcedureError(str(exc)) from exc
    if not isinstance(body, dict) or "ok" not in body:
        raise ProcedureError("content import returned no report")
    return body


def import_saved(text: str) -> dict:
    """Read an authoring document. An unknown format is refused."""
    return _report("import_saved", text)


def export_saved(document: dict, encoding: str) -> dict:
    """Write an authoring document previously returned by ``import_saved``."""
    return _report("export_saved", json.dumps(document), encoding)


def import_scenario(text: str) -> dict:
    """Read a scenario file. A missing start or unreachable place is refused."""
    return _report("import_scenario", text)


def export_scenario(document: dict, encoding: str) -> dict:
    """Write a scenario previously returned by ``import_scenario``."""
    return _report("export_scenario", json.dumps(document), encoding)


def import_path(path: str) -> dict:
    """Read one YAML or JSON file with the Rust reader that matches its shape.

    A document that names ``format`` is an authoring file. Any other mapping
    is read as a scenario. The Python scenario loader is not called.
    """
    text = Path(path).read_text(encoding="utf-8")
    if _names_format(text, path):
        return import_saved(text)
    return import_scenario(text)


def _names_format(text: str, path: str) -> bool:
    stripped = text.lstrip()
    if path.endswith(".json") or stripped.startswith("{"):
        try:
            data = json.loads(text)
        except ValueError:
            return False
    else:
        try:
            import yaml
        except ImportError:
            return "format:" in text
        data = yaml.safe_load(text)
    return isinstance(data, dict) and "format" in data
