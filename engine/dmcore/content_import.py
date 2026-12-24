"""Host adapter for the Rust YAML and JSON content reader.

The reader keeps the fields the file already wrote. It does not fill a
missing title, copy asset bytes, or invent a journal line. A refusal
returns diagnostics and no document. ``import_path`` opens a sibling
``journal_file`` when the scenario names one. Play loads a scenario
through that same reader.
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


def classify_pack_path(rel: str) -> dict:
    """Name the review action for a pack path. Rust owns the classification."""
    return _report("classify_pack_path", rel)


def extract_pdf_text(path: str, max_chars: int = 120_000) -> dict:
    """Extract the text a PDF already contains. Rust owns the extraction."""
    try:
        body = json.loads(_core("extract_pdf_text")(path, int(max_chars)))
    except ValueError as exc:
        raise ProcedureError(str(exc)) from exc
    if not isinstance(body, dict) or "ok" not in body:
        raise ProcedureError("PDF extraction returned no report")
    return body


def import_path(path: str) -> dict:
    """Read one YAML or JSON file with the Rust reader that matches its shape.

    A document that names ``format`` is an authoring file. Any other mapping
    is read as a scenario. A scenario ``journal_file`` is opened beside that
    path. The Python scenario loader is not called.
    """
    text = Path(path).read_text(encoding="utf-8")
    report = _report("import_content", text)
    document = report.get("document") if isinstance(report.get("document"), dict) else {}
    codes = [row.get("code") for row in report.get("diagnostics") or []]
    if document.get("format") or "UNKNOWN_FORMAT" in codes:
        return report
    if not report.get("ok"):
        return report
    return _report("import_scenario_file", path)
