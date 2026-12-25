"""Join links, LAN bind, and table streaming on the Rust host.

The live Python server still applies gameplay. Join URLs, LAN addresses,
bind addresses, revision headers and `/api/stream` come from
`enedi_core.table_host` when that export is present.
"""

from __future__ import annotations

import json


def _call(request: dict) -> dict | None:
    try:
        import enedi_core
    except ImportError:
        return None
    function = getattr(enedi_core, "table_host", None)
    if not callable(function):
        return None
    try:
        body = json.loads(function(json.dumps(request)))
    except (TypeError, ValueError):
        return None
    if not isinstance(body, dict) or not body.get("ok"):
        return None
    return body


def lan_ips() -> list[str] | None:
    body = _call({"op": "lan_ips"})
    if body is None:
        return None
    ips = body.get("ips")
    if not isinstance(ips, list):
        return None
    return [str(ip) for ip in ips]


def bind_host(lan: bool) -> str | None:
    body = _call({"op": "bind_host", "lan": bool(lan)})
    if body is None:
        return None
    host = body.get("host")
    return str(host) if host else None


def join_url(
    *,
    public_url: str,
    host_header: str,
    port: int,
    token: str,
    guest_token: str,
    lan_ips: list[str],
) -> str | None:
    body = _call({
        "op": "join_url",
        "public_url": public_url or "",
        "host_header": host_header or "",
        "port": int(port or 8000),
        "token": token or "",
        "guest_token": guest_token or "",
        "lan_ips": list(lan_ips),
    })
    if body is None:
        return None
    url = body.get("join_url")
    return str(url) if url else None


def join_bases(host_header: str, lan_ips: list[str]) -> list[str] | None:
    body = _call({
        "op": "join_bases",
        "host_header": host_header or "",
        "lan_ips": list(lan_ips),
    })
    if body is None:
        return None
    bases = body.get("bases")
    if not isinstance(bases, list):
        return None
    return [str(base) for base in bases]


def join_links(
    *,
    public_url: str,
    port: int,
    token: str,
    guest_token: str,
    lan: bool,
    lan_ips: list[str],
) -> list[str] | None:
    body = _call({
        "op": "join_links",
        "public_url": public_url or "",
        "port": int(port or 8000),
        "token": token or "",
        "guest_token": guest_token or "",
        "lan": bool(lan),
        "lan_ips": list(lan_ips),
    })
    if body is None:
        return None
    links = body.get("links")
    if not isinstance(links, list):
        return None
    return [str(link) for link in links]


def revision_headers(revision: int, if_none_match: str = "") -> tuple[dict[str, str], bool] | None:
    body = _call({
        "op": "revision_headers",
        "revision": int(revision),
        "if_none_match": if_none_match or "",
    })
    if body is None:
        return None
    headers = body.get("headers")
    if not isinstance(headers, dict):
        return None
    return (
        {str(key): str(value) for key, value in headers.items()},
        bool(body.get("unchanged")),
    )


def stream_event(revision: int) -> str | None:
    body = _call({"op": "stream_event", "revision": int(revision)})
    if body is None:
        return None
    event = body.get("event")
    return str(event) if event else None
