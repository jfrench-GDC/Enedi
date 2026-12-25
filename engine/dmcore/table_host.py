"""Join links, LAN bind, and table streaming on the Rust host.

The live Python server still applies gameplay. Join URLs, LAN addresses,
bind addresses, revision headers and `/api/stream` come from
`enedi_core.table_host` when that export is present.
"""

from __future__ import annotations

import json


class HostUnavailable(RuntimeError):
    """The Rust table host is required for join links, LAN bind and streaming."""


def _call(request: dict) -> dict:
    try:
        import enedi_core
    except ImportError as err:
        raise HostUnavailable("The Rust table host is not installed.") from err
    function = getattr(enedi_core, "table_host", None)
    if not callable(function):
        raise HostUnavailable("The Rust table host is not installed.")
    try:
        body = json.loads(function(json.dumps(request)))
    except (TypeError, ValueError) as err:
        raise HostUnavailable("The Rust table host reply was unreadable.") from err
    if not isinstance(body, dict) or not body.get("ok"):
        raise HostUnavailable("The Rust table host refused that request.")
    return body


def lan_ips() -> list[str]:
    body = _call({"op": "lan_ips"})
    ips = body.get("ips")
    if not isinstance(ips, list):
        raise HostUnavailable("The Rust table host returned no LAN addresses.")
    return [str(ip) for ip in ips]


def bind_host(lan: bool) -> str:
    body = _call({"op": "bind_host", "lan": bool(lan)})
    host = body.get("host")
    if not host:
        raise HostUnavailable("The Rust table host returned no bind address.")
    return str(host)


def join_url(
    *,
    public_url: str,
    host_header: str,
    port: int,
    token: str,
    guest_token: str,
    lan_ips: list[str],
) -> str:
    body = _call({
        "op": "join_url",
        "public_url": public_url or "",
        "host_header": host_header or "",
        "port": int(port or 8000),
        "token": token or "",
        "guest_token": guest_token or "",
        "lan_ips": list(lan_ips),
    })
    url = body.get("join_url")
    if not url:
        raise HostUnavailable("The Rust table host returned no join URL.")
    return str(url)


def join_bases(host_header: str, lan_ips: list[str], port: int = 0) -> list[str]:
    body = _call({
        "op": "join_bases",
        "host_header": host_header or "",
        "port": int(port or 0),
        "lan_ips": list(lan_ips),
    })
    bases = body.get("bases")
    if not isinstance(bases, list):
        raise HostUnavailable("The Rust table host returned no join bases.")
    return [str(base) for base in bases]


def join_links(
    *,
    public_url: str,
    port: int,
    token: str,
    guest_token: str,
    lan: bool,
    lan_ips: list[str],
) -> list[str]:
    body = _call({
        "op": "join_links",
        "public_url": public_url or "",
        "port": int(port or 8000),
        "token": token or "",
        "guest_token": guest_token or "",
        "lan": bool(lan),
        "lan_ips": list(lan_ips),
    })
    links = body.get("links")
    if not isinstance(links, list):
        raise HostUnavailable("The Rust table host returned no join links.")
    return [str(link) for link in links]


def revision_headers(revision: int, if_none_match: str = "") -> tuple[dict[str, str], bool]:
    body = _call({
        "op": "revision_headers",
        "revision": int(revision),
        "if_none_match": if_none_match or "",
    })
    headers = body.get("headers")
    if not isinstance(headers, dict):
        raise HostUnavailable("The Rust table host returned no revision headers.")
    return (
        {str(key): str(value) for key, value in headers.items()},
        bool(body.get("unchanged")),
    )


def stream_event(revision: int) -> str:
    body = _call({"op": "stream_event", "revision": int(revision)})
    event = body.get("event")
    if not event:
        raise HostUnavailable("The Rust table host returned no stream event.")
    return str(event)
