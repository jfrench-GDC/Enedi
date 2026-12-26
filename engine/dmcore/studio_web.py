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
import time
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
MAX_OBJECT_BYTES = 100 * 1024 * 1024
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


_SHOP_ROUTES = frozenset({
    "/submit/start", "/submit/finish", "/submit/withdraw", "/download", "/covers",
    "/admin/review", "/admin/recheck", "/install",
})


def _shop_route(path: str) -> str:
    if path.startswith("/shop/"):
        return path[5:]
    return path


def _shop_or_sync(url: str) -> str:
    """Return ``shop`` or ``sync`` when ``url`` is a shop or social-sync address."""
    try:
        target = urlsplit(url)
    except ValueError:
        return ""
    shop = urlsplit(os.environ.get("DM_PLATFORM_SHOP") or PLATFORM["DM_PLATFORM_SHOP"])
    sync = urlsplit(os.environ.get("DM_PLATFORM_SYNC") or PLATFORM["DM_PLATFORM_SYNC"])
    host = (target.scheme, target.netloc.lower())
    if host == (shop.scheme, shop.netloc.lower()):
        return "shop"
    if host == (sync.scheme, sync.netloc.lower()):
        return "sync"
    return ""


def _state_path() -> Path:
    given = os.environ.get("DM_PLATFORM_STATE")
    if given:
        return Path(given)
    return Path.home() / ".enedi" / "platform-host.json"


def _load_platform_state() -> dict:
    path = _state_path()
    if not path.is_file():
        return {}
    try:
        body = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as err:
        raise Refused("The store's saved state is unreadable.") from err
    if not isinstance(body, dict):
        raise Refused("The store's saved state is unreadable.")
    return body


def _save_platform_state(state: dict) -> None:
    path = _state_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(state), encoding="utf-8")


_COMPILED_SIGNING_SECRET = "enedi-local-signing-secret"


def _signing_secret() -> str:
    secret = (os.environ.get("DM_PLATFORM_SIGNING_SECRET") or "").strip()
    if not secret or secret == _COMPILED_SIGNING_SECRET:
        raise Refused("Set DM_PLATFORM_SIGNING_SECRET before using the shop relay.")
    return secret


def _jwks_url() -> str:
    given = (os.environ.get("NEON_AUTH_JWKS_URL") or "").strip()
    if given:
        return given
    if os.environ.get("DM_PLATFORM_LIVE") == "1":
        auth_base = os.environ.get("DM_PLATFORM_AUTH") or PLATFORM["DM_PLATFORM_AUTH"]
        return f"{auth_base.rstrip('/')}/.well-known/jwks.json"
    return ""


def _fetch_jwks(url: str) -> dict:
    try:
        with urllib.request.urlopen(url, timeout=10) as reply:
            body = json.loads(reply.read().decode("utf-8"))
    except (OSError, ValueError, json.JSONDecodeError, urllib.error.URLError):
        return {"keys": []}
    if isinstance(body, dict) and isinstance(body.get("keys"), list):
        return body
    return {"keys": []}


def _verified_sub(token: str, issuer: str, secret: str, jwks_url: str) -> str:
    if not token:
        return ""
    try:
        import enedi_core
    except ImportError:
        return ""
    verify = getattr(enedi_core, "verify_session", None)
    if not callable(verify):
        return ""
    jwks_json = json.dumps(_fetch_jwks(jwks_url)) if jwks_url else None
    try:
        claims = json.loads(verify(token, int(time.time()), issuer, secret.encode("utf-8"), jwks_json))
    except Exception:
        return ""
    return str(claims.get("sub") or "")


def _token_claims(token: str) -> dict:
    try:
        payload = token.split(".")[1]
        padded = payload + "=" * (-len(payload) % 4)
        claims = json.loads(base64.urlsafe_b64decode(padded.encode("ascii")))
    except (IndexError, ValueError, json.JSONDecodeError):
        return {}
    return claims if isinstance(claims, dict) else {}


def _claim_verified(claims: dict) -> bool:
    return claims.get("email_verified") is True or claims.get("emailVerified") is True


def _seller_account(sub: str, token: str) -> dict:
    account = {
        "name": sub,
        "email_verified": False,
        "banned": False,
        "admin": False,
        "created_at": "2026-01-01T00:00:00Z",
    }
    database_url = (os.environ.get("DATABASE_URL") or "").strip()
    if database_url:
        try:
            import enedi_core
        except ImportError:
            enedi_core = None
        lookup = getattr(enedi_core, "seller_profile", None) if enedi_core else None
        if callable(lookup):
            try:
                profile = json.loads(lookup(database_url, sub) or "null")
            except Exception:
                profile = None
            if isinstance(profile, dict):
                account.update(profile)
                account["name"] = str(profile.get("name") or sub)
                return account
    account["email_verified"] = _claim_verified(_token_claims(token))
    # Without a loaded profile these defaults are unknown, not false.
    account.pop("banned", None)
    account.pop("admin", None)
    return account


_LOCAL_ACCOUNT_KEYS = frozenset({"approved", "rejected", "reports", "created_at"})


def _store_seller_account(accounts: dict, sub: str, token: str) -> None:
    fresh = _seller_account(sub, token)
    current = accounts.get(sub)
    if not isinstance(current, dict):
        fresh.setdefault("banned", False)
        fresh.setdefault("admin", False)
        accounts[sub] = fresh
        return
    merged = dict(current)
    for key, value in fresh.items():
        if key in _LOCAL_ACCOUNT_KEYS and key in current:
            continue
        merged[key] = value
    accounts[sub] = merged


def _schedule_headers(headers: dict) -> dict:
    cleaned = {key.lower(): value for key, value in headers.items()}
    want = (os.environ.get("DM_PLATFORM_SCHEDULE_SECRET") or "").strip()
    got = cleaned.get("x-enedi-schedule-secret") or ""
    if not want or got != want:
        cleaned.pop("x-neon-trigger-invocation-id", None)
        cleaned.pop("x-enedi-schedule-secret", None)
    return cleaned


def _rewrite_objects(value, origin: str):
    if isinstance(value, str) and value.startswith("https://packages.test/") and origin:
        return origin.rstrip("/") + "/api/object/" + value[len("https://packages.test/"):]
    if isinstance(value, list):
        return [_rewrite_objects(item, origin) for item in value]
    if isinstance(value, dict):
        return {key: _rewrite_objects(child, origin) for key, child in value.items()}
    return value


def _rust_platform(kind: str, method: str, url: str, headers: dict, data: bytes | None,
                   origin: str) -> dict:
    try:
        import enedi_core
    except ImportError as err:
        raise Refused("The Rust platform host is not installed.") from err
    service = getattr(enedi_core, "platform_service", None)
    if not callable(service):
        raise Refused("The Rust platform host is not installed.")
    secret = _signing_secret()
    state = _load_platform_state()
    auth = headers.get("Authorization") or headers.get("authorization") or ""
    token = auth[7:].strip() if auth.lower().startswith("bearer ") else ""
    auth_base = PLATFORM["DM_PLATFORM_AUTH"]
    issuer = os.environ.get("DM_PLATFORM_ISSUER") or "{0.scheme}://{0.netloc}".format(
        urlsplit(os.environ.get("DM_PLATFORM_AUTH") or auth_base))
    jwks_url = _jwks_url()
    sub = _verified_sub(token, issuer, secret, jwks_url)
    if sub:
        accounts = state.setdefault("accounts", {})
        _store_seller_account(accounts, sub, token)
    path = urlsplit(url).path or "/"
    if kind == "shop":
        path = _shop_route(path)
        if path not in _SHOP_ROUTES:
            raise Refused("That shop route is not relayed.")
    body = {}
    if data:
        try:
            body = json.loads(data.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            body = {}
    providers = {
        "signing_secret": secret,
        "issuer": issuer,
        "live": os.environ.get("DM_PLATFORM_LIVE") == "1",
        "schedule_secret": (os.environ.get("DM_PLATFORM_SCHEDULE_SECRET") or "").strip(),
    }
    if jwks_url:
        providers["jwks_url"] = jwks_url
    request = {
        "op": "shop" if kind == "shop" else "sync",
        "route": path if kind == "shop" else "",
        "method": method,
        "now": int(time.time()),
        "headers": _schedule_headers(headers),
        "body": body,
        "state": state,
        "providers": providers,
    }
    reply = json.loads(service(json.dumps(request)))
    if reply.get("ok") and isinstance(reply.get("state"), dict):
        _save_platform_state(reply["state"])
    status = int(reply.get("status") or (200 if reply.get("ok") else 400))
    if reply.get("ok"):
        payload = _rewrite_objects(reply.get("result") or {}, origin)
    elif kind == "shop":
        payload = {"error": reply.get("error") or "The store refused that"}
    else:
        payload = {
            "error": reply.get("error") or "unauthorized",
            "reason": reply.get("reason") or "",
        }
    raw = json.dumps(payload).encode("utf-8")
    return {
        "status": status,
        "headers": [["Content-Type", "application/json; charset=utf-8"]],
        "body": base64.b64encode(raw).decode("ascii"),
    }


def object_signature_refusal(method: str, path: str, query: str) -> tuple[int, bytes, str] | None:
    """Return a refusal when the object URL is unsigned. None means the signature is good."""
    try:
        import enedi_core
    except ImportError as err:
        raise Refused("The Rust platform host is not installed.") from err
    secret = _signing_secret().encode("utf-8")
    key = path.removeprefix("/api/object/")
    url = f"https://packages.test/{key}?{query}"
    want = "PUT" if method in ("PUT", "POST") else "GET"
    verify = getattr(enedi_core, "verify_object_url_for", None)
    if not callable(verify):
        raise Refused("The Rust platform host is not installed.")
    try:
        verify(secret, url, int(time.time()), want)
    except Exception:
        return 403, b'{"error":"The download link is unsigned."}', "application/json; charset=utf-8"
    return None


def object_request(method: str, path: str, query: str, body: bytes) -> tuple[int, bytes, str]:
    """Serve a signed package URL on the table that owns the Rust shop."""
    refused = object_signature_refusal(method, path, query)
    if refused is not None:
        return refused
    try:
        import enedi_core
    except ImportError as err:
        raise Refused("The Rust platform host is not installed.") from err
    key = path.removeprefix("/api/object/")
    want = "PUT" if method in ("PUT", "POST") else "GET"
    secret = _signing_secret()
    state = _load_platform_state()
    if want == "PUT":
        service = enedi_core.platform_service
        reply = json.loads(service(json.dumps({
            "op": "shop",
            "route": "/upload",
            "method": "PUT",
            "now": int(time.time()),
            "state": state,
            "providers": {"signing_secret": secret},
            "body": {"key": key, "bytes_b64": base64.b64encode(body).decode("ascii")},
        })))
        if reply.get("ok") and isinstance(reply.get("state"), dict):
            _save_platform_state(reply["state"])
            return 200, b'{"stored":true}', "application/json; charset=utf-8"
        return int(reply.get("status") or 400), json.dumps({
            "error": reply.get("error") or "The upload was refused.",
        }).encode("utf-8"), "application/json; charset=utf-8"
    stored = ((state.get("objects") or {}).get(key))
    if not isinstance(stored, str):
        return 404, b'{"error":"Not available."}', "application/json; charset=utf-8"
    return 200, base64.b64decode(stored), "application/zip"


def relay(envelope: dict, origin: str = "") -> dict:
    """Forward one platform request: ``{method, url, headers: [[k, v]], body: base64|None}``.

    Shop and social-sync calls run on the Rust owner. Other platform addresses
    still relay to Neon Auth and the Data API.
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
    kind = _shop_or_sync(url)
    if kind:
        return _rust_platform(kind, method, url, headers, data, origin)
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


def write_scenario(body: dict) -> dict:
    """Write scenario text the browser already authored. Conversion stays in Studio."""
    name = _scenario_name(str(body.get("file") or ""))
    text = body.get("text")
    if not isinstance(text, str) or not text.strip():
        raise Refused("The scenario writer returned no document.")
    root = paths.scenarios_dir()
    root.mkdir(parents=True, exist_ok=True)
    path = root / name
    path.write_text(text, encoding="utf-8")
    journal = str(body.get("journal_file") or "").strip()
    journal_text = body.get("journal_text")
    if journal and isinstance(journal_text, str):
        if ".." in journal or journal.startswith("/") or "\\" in journal:
            raise Refused("Choose a scenario from the local library.")
        (root / journal).write_text(journal_text, encoding="utf-8")
    return {"ok": True, "file": name, "id": path.stem}


def pack_folder(raw: str) -> dict:
    root = Path(raw).expanduser()
    if ".." in root.parts:
        raise Refused("That pack path is not allowed.")
    files = []
    if root.is_file():
        files.append({"path": root.name, "name": root.name, "size": root.stat().st_size})
        return {"files": files}
    if not root.is_dir():
        raise Refused(f"Not a folder or file: {root}")
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(root).as_posix()
        files.append({"path": rel, "name": path.name, "size": path.stat().st_size})
    return {"files": files}


def pack_file(root: str, rel: str) -> dict:
    if not rel or ".." in Path(rel).parts or rel.startswith("/") or "\\" in rel:
        raise Refused("That pack path is not allowed.")
    base = Path(root).expanduser()
    path = base if base.is_file() else base / rel
    data = path.read_bytes()
    if data.startswith(b"%PDF"):
        return {"path": rel, "base64": base64.b64encode(data).decode("ascii")}
    try:
        return {"path": rel, "text": data.decode("utf-8")}
    except UnicodeDecodeError:
        return {"path": rel, "base64": base64.b64encode(data).decode("ascii")}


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
    return route in ("create-scenario", "pack", "scenario")
