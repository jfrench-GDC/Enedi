"""The Python rules are gone, and so is what only they needed."""

import json
import os
import re
import shutil
import sqlite3
import subprocess
import urllib.request
from contextlib import closing
from pathlib import Path

from tests import rust_table
from tests.host import seat
from tests.native_table import host_program
from tests.steps import construct, document

ROOT = Path(__file__).resolve().parents[2]
CRATES = ("core", "studio", "web", "platform/services", "tools/enedi-check")
CODE = {".rs", ".py", ".ts", ".mjs", ".js", ".sh", ".yml", ".yaml", ".toml", ".html"}


def _tracked(*folders):
    """Files that git holds or would add. A folder of build output is not one."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *folders],
        cwd=ROOT, capture_output=True, text=True, check=True, timeout=60).stdout
    return [ROOT / name for name in listed.split("\0") if name and (ROOT / name).is_file()]


def _text(path):
    return path.read_text(encoding="utf-8", errors="replace")


def _shipped(path):
    """Rust that ships, without its tests."""
    return re.split(r"\n#\[cfg\(test\)\]\nmod ", _text(path))[0]


def _book():
    mark = construct("mark", "Mark", [
        {"op": "roll", "as": "throw", "count": {"lit": 1}, "sides": 6},
    ], cost=[{"resource": "light", "amount": 1}])
    mark["player_action"] = True
    return document([mark], revision="alone",
                    resources=[{"id": "light", "label": "Light", "initial": 1, "max": 1, "owner": "personal"}])


def test_requirement_r3_rust_alone_decides_and_no_other_rules_engine_is_here(tmp_path, monkeypatch):
    """R3. Eligibility, price and result come from Rust, and there is nothing else to ask."""
    called = tmp_path / "python-was-called"
    trap = tmp_path / "trap" / "python3"
    trap.parent.mkdir()
    trap.write_text(f"#!/bin/sh\necho \"$@\" >> '{called}'\nexit 1\n", encoding="utf-8")
    trap.chmod(0o755)
    shutil.copy(trap, trap.with_name("python"))
    rust_table.build()
    before, rust_table.Program.running = rust_table.Program.running, None
    monkeypatch.setattr(rust_table, "build", lambda: str(rust_table.PROGRAM))
    monkeypatch.setenv("PATH", str(trap.parent))
    monkeypatch.setenv("DM_PYTHON", str(trap))
    try:
        engine = seat(_book(), "alone")
        table = engine.table
        assert table.offer("pc", "mark")["blocked"] == ""
        table.play("pc", "mark")
        assert table.value("pc", "light") == 0
        assert table.offer("pc", "mark")["blocked"] == "Insufficient Light"
        assert table.replay()["session"] == table.campaign["session"]
    finally:
        rust_table.Program.running = before
    assert not called.exists(), _text(called)

    monkeypatch.undo()
    files = _tracked()
    assert not [path for path in files if "dmcore" in path.relative_to(ROOT).parts]
    # A Python file can still start the app and look at it. It can't be handed the rules.
    imports = re.compile(r"^\s*(?:from|import) (?:enedi_core|dmcore)\b", re.M)
    assert not [path for path in files if path.suffix == ".py" and imports.search(_text(path))]
    for crate in CRATES:
        manifest = _text(ROOT / crate / "Cargo.toml") + _text(ROOT / crate / "Cargo.lock")
        assert not re.search(r"pyo3|maturin|mnestic", manifest), crate


def _open(program, folder):
    """Start the table program alone: no other program to call, no folder of ours beside it."""
    return subprocess.Popen(
        [str(program), "--db", str(folder / "t.sqlite"), "--campaign", "t",
         "--scenario", str(folder / "content/scenarios/cellar.yaml")],
        cwd=folder, env={"PATH": "/nowhere", "ENEDI_HOST_TOKEN": "hosttok", "ENEDI_GUEST_TOKEN": "guesttok",
                         **{name: os.environ[name] for name in ("SYSTEMROOT", "TEMP") if name in os.environ}},
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)


def test_requirement_r4_the_rules_are_inside_the_host_and_others_get_no_screen(tmp_path):
    """R4. The host is one file with the rules in it. A save that names other rules opens no table."""
    program = Path(shutil.copy(host_program(), tmp_path / Path(host_program()).name))
    for name in ("scenarios", "rulesets"):
        (tmp_path / "content" / name).mkdir(parents=True)
    shutil.copy(ROOT / "engine/rulesets/ash-ledger.json", tmp_path / "content/rulesets")
    (tmp_path / "content/scenarios/cellar.yaml").write_text(
        "id: cellar\ntitle: Cellar\nruleset: ash-ledger\nstarting_location: hall\n"
        "locations:\n- {id: hall, name: Hall}\nparty:\n- {id: ada, name: Ada, hp: 8, max_hp: 8}\n", "utf-8")
    table = _open(program, tmp_path)
    try:
        said = table.stdout.readline()
        assert said, table.stderr.read()
        base = "http://" + said.split()[1]
        request = urllib.request.Request(base + "/api/state", headers={"Cookie": "dm_token=hosttok"})
        with urllib.request.urlopen(request, timeout=20) as reply:
            assert "authored" in json.loads(reply.read())
    finally:
        table.kill()
        table.communicate()

    save = tmp_path / "t.sqlite"
    with closing(sqlite3.connect(save)) as file:
        file.execute("DELETE FROM session_host")
        row = {"id": "t", "scenario_id": "cellar", "ruleset": "ash-ledger", "created_at": "", "updated_at": "",
               "current_location": "hall", "procedure_state": json.dumps({"executor": "future"})}
        file.execute(f"INSERT INTO campaigns ({', '.join(row)}) VALUES ({', '.join('?' * len(row))})",
                     tuple(row.values()))
        file.commit()
    kept = save.read_bytes()
    table = _open(program, tmp_path)
    said, why = table.communicate(timeout=60)
    assert (table.returncode, said) == (1, ""), why
    assert "version of Enedi" in why
    assert save.read_bytes() == kept


def test_requirement_30_nothing_is_kept_that_nobody_uses():
    """Every flag, setting, build option and request has someone at the other end."""
    everything = {path: _text(path) for path in _tracked() if path.suffix in CODE or path.suffix == ".md"}
    core = [path for path in everything if path.suffix == ".rs" and (ROOT / "core/src") in path.parents]
    studio = [path for path in everything if path.suffix == ".rs" and (ROOT / "studio/src") in path.parents]
    unused = []

    for program in ("enedi_host", "enedi_platform_host"):
        source = ROOT / f"core/src/bin/{program}.rs"
        for flag in sorted(set(re.findall(r'"(--[a-z-]+)"', _text(source)))):
            named = re.compile(re.escape(flag) + r"(?![a-z-])")
            explained = re.search(rf"//!.*{re.escape(flag)}\b", _text(source))
            if not explained and not any(named.search(text) for path, text in everything.items()
                                         if path not in (source, Path(__file__).resolve())):
                unused.append(f"{program} {flag}")

    settings = {}
    for path in core + studio:
        for name in re.findall(r'"((?:DM|ENEDI)_[A-Z_0-9]+)"', _shipped(path)):
            settings.setdefault(name, set()).add(path)
    for name, readers in sorted(settings.items()):
        named = re.compile(rf"\b{name}\b")
        others = [path for path, text in everything.items() if path not in readers and named.search(text)]
        if not others and len(readers) == 1 and not any(re.search(rf"//[/!].*\b{name}\b", everything[path]) for path in readers):
            unused.append(f"setting {name}")

    for crate in CRATES:
        options = re.search(r"\n\[features\]\n(.*?)(?=\n\[|\Z)", _text(ROOT / crate / "Cargo.toml"), re.S)
        for option in re.findall(r"^([a-z][\w-]*) *=", options.group(1), re.M) if options else ():
            asked = f'feature = "{option}"'
            if option != "default" and not any(asked in text for path, text in everything.items()
                                               if path.suffix == ".rs" and (ROOT / crate) in path.parents):
                unused.append(f"{crate} option {option}")

    served = "\n".join(_shipped(path) for path in core)
    for path in studio:
        for asked in set(re.findall(r'"(/api/[a-z_/]+)["?{]', _shipped(path))):
            if asked not in served:
                unused.append(f"{path.relative_to(ROOT)} asks for {asked}")

    assert not unused, "\n".join(unused)

    # What went with the Python rules is refused by name, not taken and ignored.
    for flag in ("--force", "--non-deterministic", "--play-source"):
        done = subprocess.run([host_program(), flag], capture_output=True, text=True, timeout=60, check=False)
        assert (done.returncode, done.stderr.strip()) == (2, f"unknown argument {flag}")
