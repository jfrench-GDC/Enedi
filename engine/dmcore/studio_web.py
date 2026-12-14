"""What Studio's browser build asks of the table that served it.

The desktop app runs Python beside itself for the scenario shelf, the rules
catalog, saves and checks; in the browser the table runs the same scripts on
the host and answers over ``/api/studio/*``. Browsers also refuse to send the
``Origin`` and ``Cookie`` headers Neon Auth needs and hide its ``Set-Cookie``
replies, so platform calls go through :func:`relay`, which forwards only to the
Enedi platform addresses this table is configured with.
"""

from __future__ import annotations

import base64
import json
import os
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import unquote, urlsplit

from . import paths

# The same addresses and overrides as Studio's platform client.
PLATFORM = {
    "DM_PLATFORM_AUTH": "https://ep-orange-violet-bgpbc8fe.neonauth.c-9.eu-central-1.aws.neon.tech/enedi/auth",
    "DM_PLATFORM_REST": "https://ep-orange-violet-bgpbc8fe.apirest.c-9.eu-central-1.aws.neon.tech/enedi/rest/v1",
    "DM_PLATFORM_SYNC": "https://br-falling-salad-bge6drs1-socialsync.compute.c-9.eu-central-1.aws.neon.tech/",
    "DM_PLATFORM_SHOP": "https://br-falling-salad-bge6drs1-shop.compute.c-9.eu-central-1.aws.neon.tech",
}
RELAY_METHODS = frozenset({"GET", "POST", "PUT", "PATCH", "DELETE"})
RELAY_LIMIT = 16 * 1024 * 1024
# Hop-by-hop and framing headers belong to each leg, not the request.
_DROPPED = frozenset({"host", "content-length", "connection", "accept-encoding",
                      "transfer-encoding", "keep-alive", "upgrade", "te", "trailer"})

CATALOG_ACTIONS = frozenset({"--save", "--reset", "--check-character", "--check-kernels",
                             "--preview-kernels", "--preview-quorum", "--light-reading"})
CATALOG_WRITES = frozenset({"--save", "--reset"})
PACK_ACTIONS = frozenset({"--scan", "--commit", "--save-queue"})
PICTURE_KINDS = ("art", "portraits", "icons")
PICTURE_TYPES = {".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg",
                 ".gif": "image/gif", ".webp": "image/webp"}
SCRIPT_TIMEOUT = 300


class Refused(ValueError):
    """A request the relay or a host tool will not carry out."""


# -- platform relay --

def platform_bases() -> list[str]:
    return [os.environ.get(name) or default for name, default in PLATFORM.items()]


def relay_allowed(url: str) -> bool:
    """True when ``url`` sits under one of the platform addresses."""
    try:
        target = urlsplit(url)
    except ValueError:
        return False
    if target.scheme not in ("https", "http") or target.username or target.password:
        return False
    if ".." in unquote(target.path).split("/") or "\\" in unquote(target.path):
        return False
    for base in platform_bases():
        root = urlsplit(base)
        if (target.scheme, target.netloc.lower()) != (root.scheme, root.netloc.lower()):
            continue
        prefix = root.path.rstrip("/")
        if not prefix or target.path == prefix or target.path.startswith(prefix + "/"):
            return True
    return False


class _Unfollowed(urllib.request.HTTPRedirectHandler):
    """A redirect is the caller's to see; following it could leave the platform."""

    def redirect_request(self, *args, **kwargs):
        return None


_OPENER = urllib.request.build_opener(_Unfollowed)


def relay(envelope: dict) -> dict:
    """Forward one platform request: ``{method, url, headers: [[k, v]], body: base64|None}``.

    Returns ``{status, headers: [[k, v]], body: base64}`` for any upstream status,
    raises :class:`Refused` for a target off the platform and ``OSError`` when the
    platform cannot be reached.
    """
    method = str(envelope.get("method") or "GET").upper()
    url = str(envelope.get("url") or "")
    if method not in RELAY_METHODS:
        raise Refused("that method is not relayed")
    if not relay_allowed(url):
        raise Refused("only Enedi platform addresses are relayed")
    headers = {}
    for pair in envelope.get("headers") or []:
        if (isinstance(pair, (list, tuple)) and len(pair) == 2
                and all(isinstance(part, str) for part in pair)
                and pair[0].lower() not in _DROPPED):
            headers[pair[0]] = pair[1]
    raw = envelope.get("body")
    data = base64.b64decode(raw) if isinstance(raw, str) and raw else None
    request = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        reply = _OPENER.open(request, timeout=SCRIPT_TIMEOUT)
    except urllib.error.HTTPError as status:
        reply = status
    with reply:
        body = reply.read(RELAY_LIMIT + 1)
        code = getattr(reply, "status", None) or reply.code
        sent = [[name, value] for name, value in reply.headers.items()]
    if len(body) > RELAY_LIMIT:
        raise Refused("the platform's reply is too large to relay")
    return {"status": int(code), "headers": sent, "body": base64.b64encode(body).decode("ascii")}


# -- the host's files --

def _scenario_name(name: str) -> str:
    name = str(name or "")
    if not name or Path(name).name != name or not name.endswith((".yaml", ".yml")):
        raise Refused("pick a scenario file from the library")
    return name


def scenario_files() -> dict:
    """Every scenario document, as text; Studio parses them as it does on the desktop."""
    root = paths.scenarios_dir()
    files = []
    for path in sorted(root.glob("*.y*ml")) if root.is_dir() else []:
        if path.suffix in (".yaml", ".yml") and path.is_file():
            try:
                files.append({"file": path.name, "text": path.read_text(encoding="utf-8")})
            except (OSError, UnicodeDecodeError):
                continue
    return {"files": files}


def scenario_file(name: str) -> dict:
    name = _scenario_name(name)
    path = paths.scenarios_dir() / name
    if not path.is_file():
        raise Refused("that scenario is not in the library")
    return {"file": name, "text": path.read_text(encoding="utf-8")}


def picture(owner: str = "", name: str = "", path: str = "") -> Path | None:
    """A picture beside a scenario: ``owner.yaml|name`` resolved as Studio does
    (``*.art``, ``*.art/rulesets``, ``*.portraits``, ``*.icons``), or a path inside
    one of those folders."""
    root = paths.scenarios_dir().resolve()
    if path:
        target = (root / unquote(path)).resolve()
        if root not in target.parents or target.suffix.lower() not in PICTURE_TYPES:
            return None
        folder = target.relative_to(root).parts[0]
        if Path(folder).suffix.lstrip(".") not in PICTURE_KINDS:
            return None
        return target if target.is_file() else None
    try:
        owner = _scenario_name(owner)
    except Refused:
        return None
    if (not name or any(mark in name for mark in "/\\|") or name in (".", "..")
            or Path(name).suffix.lower() not in PICTURE_TYPES):
        return None
    stem = Path(owner).stem
    for kind in PICTURE_KINDS:
        folder = root / f"{stem}.{kind}"
        for candidate in (folder / name, *((folder / "rulesets" / name,) if kind == "art" else ())):
            if candidate.is_file():
                return candidate
    return None


def picture_type(path: Path) -> str:
    return PICTURE_TYPES[path.suffix.lower()]


# -- host tools --

def build_catalog_script() -> Path:
    """Bundled beside the engine, or in ``studio/`` in a checkout (as Studio looks)."""
    bundled = paths.ENGINE_DIR / "build_catalog.py"
    return bundled if bundled.is_file() else paths.ENGINE_DIR.parent / "studio" / "build_catalog.py"


def _run(args: list[str], payload=None):
    env = {**os.environ, "PYTHONPATH": str(paths.ENGINE_DIR), "PYTHONDONTWRITEBYTECODE": "1"}
    stdin = None if payload is None else json.dumps(payload).encode("utf-8")
    try:
        done = subprocess.run([sys.executable, *args], input=stdin, capture_output=True,
                              cwd=paths.ENGINE_DIR, env=env, timeout=SCRIPT_TIMEOUT)
    except subprocess.TimeoutExpired:
        raise Refused("the host took too long to answer") from None
    if done.returncode != 0:
        error = done.stderr.decode("utf-8", "replace").strip()
        raise Refused(error.splitlines()[-1] if error else "the host tool failed")
    try:
        return json.loads(done.stdout or b"null")
    except json.JSONDecodeError:
        raise Refused("the host tool sent an unreadable reply") from None


def rules_catalog():
    return _run([str(build_catalog_script())])


def catalog(action: str, payload):
    if action not in CATALOG_ACTIONS:
        raise Refused("that catalog action is not available")
    return _run([str(build_catalog_script()), action], payload if payload is not None else {})


def author(body: dict):
    return _run(["-m", "dmcore.studio_author", "--root", str(paths.scenarios_dir())], body)


def pack(action: str, payload):
    if action not in PACK_ACTIONS:
        raise Refused("that pack action is not available")
    return _run(["-m", "dmcore.pack_import", action], payload if payload is not None else {})


def create_scenario(body: dict) -> dict:
    from . import pack_import

    path = pack_import.create_scenario_file(
        scenario_id=str(body.get("scenario_id") or "imported-pack"),
        title=str(body.get("title") or "Imported Pack"),
        ruleset=str(body.get("ruleset") or "ember-lite"),
        scenarios_dir=paths.scenarios_dir(),
    )
    return {"ok": True, "path": str(path), "file": path.name, "id": path.stem}


def writes(route: str, body: dict) -> bool:
    """Whether a ``/api/studio`` POST changes the host's files (host-only) or only reads."""
    if route == "catalog":
        return str(body.get("action") or "") in CATALOG_WRITES
    if route == "author":
        payload = body if isinstance(body, dict) else {}
        return not payload.get("dry")
    return route in ("create-scenario", "pack")
