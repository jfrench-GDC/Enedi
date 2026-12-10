"""Where dmcore finds content and runtime data.

Studio sets ``DM_CONTENT`` (writable scenarios and rulesets) and ``DM_DATA``
(settings, campaign databases, staging). From a source checkout both default
to the prototype folder.
"""

from __future__ import annotations

import os
from pathlib import Path

PROTOTYPE = Path(__file__).resolve().parents[1]


def content_root() -> Path:
    env = os.environ.get("DM_CONTENT")
    return Path(env) if env else PROTOTYPE


def scenarios_dir() -> Path:
    return content_root() / "scenarios"


def rulesets_dir() -> Path:
    return content_root() / "rulesets"


def data_dir() -> Path:
    env = os.environ.get("DM_DATA")
    if env:
        return Path(env)
    legacy = os.environ.get("DM_PROTOTYPE")
    return (Path(legacy) if legacy else PROTOTYPE) / "data"


def studio_web_dir() -> Path | None:
    """Studio's browser build, when there is one: ``DM_STUDIO_WEB`` (empty turns it off),
    then ``studio-web`` bundled beside dmcore, then ``studio/target/web`` in a checkout."""
    env = os.environ.get("DM_STUDIO_WEB")
    if env == "":
        return None
    roots = [Path(env)] if env else [PROTOTYPE / "studio-web", PROTOTYPE.parent / "studio" / "target" / "web"]
    return next((root for root in roots
                 if (root / "index.html").is_file() and (root / "app_bg.wasm").is_file()), None)
