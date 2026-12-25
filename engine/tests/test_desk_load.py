"""Desk polls, load errors, and theater animation stay on the later state."""
from __future__ import annotations

import shutil
import subprocess
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DESK = ROOT / "web" / "src" / "desk.rs"


class TestDeskLoad(unittest.TestCase):
    def test_stale_polls_do_not_overwrite_newer_desk_state(self) -> None:
        desk = DESK.read_text(encoding="utf-8")
        self.assertIn("may_apply_poll", desk)
        self.assertIn("begin_mutation", desk)
        self.assertIn("player_action_sets_busy", desk)
        load_player = desk.split("async fn load_player()", 1)[1].split("fn render_player()", 1)[0]
        self.assertIn("may_apply_poll", load_player)
        load_gm = desk.split("async fn load_gm()", 1)[1].split("fn render_gm()", 1)[0]
        self.assertIn("may_apply_poll", load_gm)
        chips = desk.split("fn bind_player_chips()", 1)[1].split("async fn send_player_turn()", 1)[0]
        self.assertIn("begin_mutation", chips)
        self.assertIn("player_begin_mutation", chips)

    def test_load_errors_show_the_table_refusal(self) -> None:
        desk = DESK.read_text(encoding="utf-8")
        load_player = desk.split("async fn load_player()", 1)[1].split("fn render_player()", 1)[0]
        load_gm = desk.split("async fn load_gm()", 1)[1].split("fn render_gm()", 1)[0]
        self.assertIn("load_failure_message", load_player)
        self.assertIn("load_failure_message", load_gm)
        self.assertNotIn('player_error("Can\'t reach the table.")', load_player)
        self.assertNotIn(
            'gm_error("Cannot reach the PC. Is the server still running?")',
            load_gm,
        )

    def test_character_updates_keep_an_active_desk_lock(self) -> None:
        desk = DESK.read_text(encoding="utf-8")
        apply = desk.split("pub fn apply_player_state(", 1)[1].split("pub fn player_error_public", 1)[0]
        self.assertIn("apply_local_update", apply)
        self.assertNotIn("player_end_mutation", apply)
        self.assertNotIn("player_begin_mutation", apply)

    def test_a_failed_newer_poll_settles_before_an_older_poll_can_apply(self) -> None:
        desk = DESK.read_text(encoding="utf-8")
        load_player = desk.split("async fn load_player()", 1)[1].split("fn render_player()", 1)[0]
        load_gm = desk.split("async fn load_gm()", 1)[1].split("fn render_gm()", 1)[0]
        player_err = load_player.split("Err(err) => {", 1)[1]
        gm_err = load_gm.split("Err(err) => {", 1)[1]
        self.assertIn("settle_poll", player_err)
        self.assertIn("settle_poll", gm_err)

    def test_theater_animation_cancels_the_previous_loop(self) -> None:
        desk = DESK.read_text(encoding="utf-8")
        paint = desk.split("fn paint_theater(", 1)[1].split("fn bind_rail()", 1)[0]
        self.assertIn("theater_should_animate", paint)
        self.assertIn("theater_tick_applies", paint)
        self.assertIn("clear_timeout", paint)
        self.assertNotIn("std::mem::forget(tick)", paint)

    @unittest.skipUnless(shutil.which("cargo"), "cargo is not installed")
    def test_desk_load_and_theater_rules_hold(self) -> None:
        for name in ("desk_load::", "theater::"):
            run = subprocess.run(
                [
                    "cargo",
                    "test",
                    "--locked",
                    "--manifest-path",
                    str(ROOT / "web" / "Cargo.toml"),
                    name,
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            self.assertEqual(run.returncode, 0, run.stderr or run.stdout)


if __name__ == "__main__":
    unittest.main()
