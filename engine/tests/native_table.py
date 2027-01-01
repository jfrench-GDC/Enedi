"""The table host as a browser meets it: one running program, asked over HTTP.

Nothing here reads Python's rules. ``Desk`` is one browser with its own cookies,
and ``NativeTable`` is the program ``core/src/bin/enedi_host.rs`` with a save.
"""

import http.cookiejar
import json
import os
import subprocess
import urllib.error
import urllib.request
from pathlib import Path

from tests.rust_table import ENGINE, TARGET

HOST_TOKEN = "host-token"
GUEST_TOKEN = "guest-token"
WRITTEN = """
id: room
title: Three seats
starting_location: room
setup: Three seats at the table.
locations: [{id: room, name: Room, description: A bare room.}]
party:
- {id: alpha, name: Alpha, hp: 2, max_hp: 2}
- {id: beta, name: Beta, hp: 2, max_hp: 2}
- {id: gamma, name: Gamma, hp: 2, max_hp: 2}
procedures:
- id: mark
  label: Mark
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
"""


def host_program() -> str:
    """The host that ``ENEDI_HOST`` names, or the one this checkout built."""
    name = "enedi_host" + (".exe" if os.name == "nt" else "")
    named = os.environ.get("ENEDI_HOST") or ""
    for path in (Path(named) if named else None, TARGET / "debug" / name, TARGET / "release" / name):
        if path is not None and path.is_file():
            return str(path)
    raise AssertionError("build enedi_host before this test")


class Desk:
    """One browser at the table: it keeps its cookies."""

    def __init__(self, port: int, token: str, *, gm: bool = False) -> None:
        self.base = f"http://127.0.0.1:{port}"
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))
        self.page = "/gm" if gm else "/join"
        self.headers = {}
        self.opened = self.open(token)

    def open(self, token: str) -> int:
        return self.raw("GET", f"{self.page}?k={token}")[0]

    def raw(self, method: str, path: str, data: bytes | None = None, **headers) -> tuple[int, str, bytes]:
        """Status, content type and body. The reply's other headers stay in ``headers``."""
        request = urllib.request.Request(self.base + path, data=data, method=method,
                                         headers={key.replace("_", "-"): value for key, value in headers.items()})
        if data is not None:
            request.add_header("Content-Type", "application/json")
        try:
            reply = self.opener.open(request, timeout=60)
        except urllib.error.HTTPError as refused:
            reply = refused
        with reply:
            self.headers = reply.headers
            return reply.status, reply.headers.get("Content-Type", ""), reply.read()

    def get(self, path: str) -> tuple[int, dict]:
        status, _, body = self.raw("GET", path)
        return status, json.loads(body)

    def post(self, path: str, body: dict | None = None) -> tuple[int, dict]:
        status, _, reply = self.raw("POST", path, json.dumps(body or {}).encode())
        return status, json.loads(reply)


class NativeTable:
    """The program with one save in ``tmp``. ``stop`` and ``start`` are a restart."""

    def __init__(self, tmp: Path, scenario: Path, content: Path, *extra: str, seed: str = "7",
                 host: str = HOST_TOKEN, guest: str = GUEST_TOKEN, env: dict | None = None) -> None:
        # The desk page only has to exist; these tests read what it would ask for.
        web = Path(tmp) / "web"
        web.mkdir(exist_ok=True)
        (web / "index.html").write_text("<title>desk</title>", encoding="utf-8")
        (web / "app_bg.wasm").write_bytes(b"\0asm")
        self.args = [host_program(), "--db", str(Path(tmp) / "native.sqlite"), "--campaign", "parity",
                     "--bind", "127.0.0.1:0", *extra]
        self.env = {**os.environ, "ENEDI_HOST_TOKEN": host, "ENEDI_GUEST_TOKEN": guest,
                    "DM_CONTENT": str(content), "DM_ENGINE_DIR": str(ENGINE),
                    "ENEDI_CATALOG_SEED": seed, "DM_STUDIO_WEB": str(web), **(env or {})}
        self.host, self.guest = host, guest
        self.start(scenario, "--reset")

    def start(self, scenario: Path, *extra: str) -> None:
        self.proc = subprocess.Popen(
            [*self.args, "--scenario", str(scenario), *extra], cwd=ENGINE, env=self.env,
            stdout=subprocess.PIPE, text=True)
        line = self.proc.stdout.readline()
        if not line.startswith("enedi-host "):
            self.stop()
            raise AssertionError(line or "the table host stopped before it opened")
        self.port = int(line.strip().rsplit(":", 1)[1])

    def stop(self) -> None:
        self.proc.terminate()
        self.proc.wait(timeout=20)
        self.proc.stdout.close()

    def gm(self) -> Desk:
        return Desk(self.port, self.host, gm=True)

    def player(self, seat: str = "", token: str = "") -> Desk:
        """A browser at the join page, in ``seat`` when one is named."""
        desk = Desk(self.port, token or self.guest)
        if seat:
            status, said = desk.post("/api/seats/claim", {"seat": seat})
            assert status == 200, said
        return desk


def written_table(tmp: Path, text: str = WRITTEN, extra: tuple = (), **more) -> NativeTable:
    """A host with one written game on its shelf."""
    shelf = Path(tmp) / "content"
    (shelf / "scenarios").mkdir(parents=True)
    (shelf / "rulesets").mkdir()
    scenario = shelf / "scenarios" / "room.yaml"
    scenario.write_text(text, encoding="utf-8")
    return NativeTable(Path(tmp), scenario, shelf, *extra, **more)
