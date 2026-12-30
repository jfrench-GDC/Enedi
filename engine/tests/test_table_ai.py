"""The GM a table was given reaches the native host and its worker."""

from __future__ import annotations

import socket
from pathlib import Path

import pytest

from dmcore.provider import OllamaProvider, RoutedProvider, ScriptedProvider
from dmcore.serve import build_app, catalog_dispatch, table_ai_env, worker_provider

SCENARIO = Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml"
SETTINGS = ("DM_PROVIDER", "DM_MODEL", "DM_NARRATOR_MODEL", "DM_DECIDER_MODEL",
            "DM_OLLAMA_URL", "DM_OPENAI_MODEL", "DM_OPENAI_URL", "DM_OPENAI_KEY")


@pytest.fixture(autouse=True)
def no_settings(monkeypatch):
    for name in SETTINGS:
        monkeypatch.delenv(name, raising=False)


def _closed_port() -> int:
    with socket.socket() as held:
        held.bind(("127.0.0.1", 0))
        return held.getsockname()[1]


def test_the_flags_become_the_settings_the_host_reads():
    assert table_ai_env("openai", model="house") == {
        "DM_PROVIDER": "openai", "DM_TABLE_MANUAL": "", "DM_OPENAI_MODEL": "house"}
    routed = table_ai_env("routed", model="teller", decider="judge")
    assert routed["DM_NARRATOR_MODEL"] == "teller"
    assert routed["DM_DECIDER_MODEL"] == "judge"
    assert table_ai_env("ollama", model="teller", manual=True) == {"DM_TABLE_MANUAL": "1"}


def test_a_chosen_model_is_kept_while_its_server_is_down(monkeypatch):
    monkeypatch.setenv("DM_OLLAMA_URL", f"http://127.0.0.1:{_closed_port()}")
    assert isinstance(worker_provider(manual=False), ScriptedProvider)
    monkeypatch.setenv("DM_PROVIDER", "auto")
    assert isinstance(worker_provider(manual=False), ScriptedProvider)
    monkeypatch.setenv("DM_PROVIDER", "ollama")
    assert isinstance(worker_provider(manual=False), OllamaProvider)
    assert isinstance(worker_provider(manual=True), ScriptedProvider)
    monkeypatch.setenv("DM_PROVIDER", "routed")
    assert isinstance(worker_provider(manual=False), RoutedProvider)


def test_a_catalogue_turn_with_no_reply_changes_nothing(tmp_path, monkeypatch):
    monkeypatch.setenv("DM_PROVIDER", "openai")
    monkeypatch.setenv("DM_OPENAI_MODEL", "house-model")
    monkeypatch.setenv("DM_OPENAI_KEY", "a-key-nobody-may-see")
    monkeypatch.setenv("DM_OPENAI_URL", f"http://127.0.0.1:{_closed_port()}/v1")
    app = build_app(str(SCENARIO), db=str(tmp_path / "table.sqlite"), campaign_id="table",
                    provider=worker_provider(manual=False), seed=7, reset=True,
                    token="worker", manual=False, validate=True)
    try:
        before = list(app.transcript)
        status, body = catalog_dispatch(app, {
            "method": "POST", "path": "/api/turn", "seat": "pc", "gm": False,
            "body": {"text": "I listen."}})
        assert status == 502
        assert "house-model did not answer" in body["error"]
        assert "a-key-nobody-may-see" not in str(body)
        assert app.transcript == before
        assert "I listen." not in str(body["state"]["transcript"])
    finally:
        app.store.close()


def test_the_gm_desk_narrates_a_catalogue_table_a_person_runs(tmp_path):
    app = build_app(str(SCENARIO), db=str(tmp_path / "table.sqlite"), campaign_id="table",
                    provider=worker_provider(manual=True), seed=7, reset=True,
                    token="worker", manual=True, validate=True)
    try:
        def say(text, **who):
            status, body = catalog_dispatch(app, {
                "method": "POST", "path": "/api/turn", "body": {"text": text, "as": "gm"}, **who})
            assert status == 200, body
            return app.transcript[-1]

        assert say("The bell stops.", seat="", gm=True)["role"] == "gm"
        # A player who asks for the GM's voice is still a player.
        assert say("The bell stops.", seat="pc", gm=False)["role"] == "player"
    finally:
        app.store.close()
