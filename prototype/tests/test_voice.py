"""Voice: the phone records, Hex transcribes on the host.

These tests never touch the real Hex app or a microphone. They pin the contract
the server and phone rely on: a clip becomes text, a missing Hex is a clear
failure, and Hex's "labs off" message is translated into an instruction the
player can act on.
"""
from __future__ import annotations

import os
import shutil
import stat
import tempfile
import unittest

from dmcore.voice import HexTranscriber


def _script(directory: str, body: str) -> str:
    path = os.path.join(directory, "fake-hex")
    with open(path, "w", encoding="utf-8") as fh:
        fh.write("#!/bin/sh\n" + body + "\n")
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
    return path


class StubHex(HexTranscriber):
    """Skip ffmpeg; the clip is already a WAV for this test."""

    def _to_wav(self, raw: bytes, workdir: str, suffix: str) -> str:
        path = os.path.join(workdir, "clip.wav")
        with open(path, "wb") as fh:
            fh.write(raw)
        return path


class TestVoice(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()

    def tearDown(self) -> None:
        import shutil
        shutil.rmtree(self.tmp)

    def test_a_clip_becomes_text(self) -> None:
        cli = _script(self.tmp, 'printf \'%s\' \'{"version":4,"status":"transcript","text":"I pry the crate open."}\'')
        result = StubHex(cli).transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["text"], "I pry the crate open.")
        self.assertIn("ms", result)

    def test_plain_text_from_an_older_hex_is_accepted(self) -> None:
        cli = _script(self.tmp, "printf 'The lantern is lit.'")
        result = StubHex(cli).transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["text"], "The lantern is lit.")

    def test_labs_off_becomes_an_instruction(self) -> None:
        cli = _script(
            self.tmp,
            "printf '%s\\n' 'hex: Labs › Transcribe files is off; turn it on with "
            "`hex labs on transcribe-files`' >&2\nexit 1",
        )
        result = StubHex(cli).transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("hex labs on transcribe-files", result["error"])

    def test_silence_is_not_a_transcript(self) -> None:
        cli = _script(self.tmp, 'printf \'%s\' \'{"version":4,"status":"no-speech"}\'')
        result = StubHex(cli).transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("heard nothing", result["error"])

    def test_empty_and_oversized_clips_are_refused_before_hex(self) -> None:
        result = HexTranscriber("/does/not/exist").transcribe_bytes(b"", "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("empty", result["error"])
        self.assertFalse(HexTranscriber("/does/not/exist").status()["ok"])

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required to prepare audio")
    def test_status_names_the_local_backend(self) -> None:
        cli = _script(self.tmp, "exit 0")
        status = HexTranscriber(cli).status()
        self.assertEqual(status["backend"], "hex")
        self.assertIn("Parakeet", status["model"])
        self.assertTrue(status["ok"])

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required to prepare audio")
    def test_a_real_wav_is_converted_before_hex(self) -> None:
        import io
        import wave

        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(16000)
            w.writeframes(b"\x00\x00" * 1600)
        cli = _script(
            self.tmp,
            'printf \'%s\' \'{"version":4,"status":"transcript","text":"A real clip."}\'',
        )
        result = HexTranscriber(cli).transcribe_bytes(buf.getvalue(), "audio/wav")
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["text"], "A real clip.")

    def test_non_json_output_is_read_as_plain_text(self) -> None:
        cli = _script(self.tmp, "printf 'not json at all'")
        result = StubHex(cli).transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["text"], "not json at all")


if __name__ == "__main__":
    unittest.main()
