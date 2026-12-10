"""Voice: a clip becomes text through local Parakeet.

These tests never download the model or open a microphone. They pin the
contract the desk relies on: empty audio is refused, a missing model is a
clear failure, and a decoded clip becomes editable text.
"""

from __future__ import annotations

import io
import os
import shutil
import tarfile
import tempfile
import unittest
import wave

from pathlib import Path

from dmcore.voice import MODEL_DIRNAME, ParakeetTranscriber, default_cache, install_archive, model_ready


class TestVoice(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.mkdtemp()

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp)

    def test_windows_and_mac_keep_the_weights_in_the_user_cache(self) -> None:
        home = Path("/Users/ada")
        mac = default_cache("darwin", home, {})
        self.assertEqual(
            mac,
            home / "Library" / "Caches" / "DungeonMaster" / "parakeet" / MODEL_DIRNAME,
        )
        windows = default_cache(
            "win32",
            Path(r"C:\Users\ada"),
            {"LOCALAPPDATA": r"C:\Users\ada\AppData\Local"},
        )
        self.assertEqual(
            windows,
            Path(r"C:\Users\ada\AppData\Local") / "DungeonMaster" / "parakeet" / MODEL_DIRNAME,
        )

    def test_empty_and_oversized_clips_are_refused(self) -> None:
        voice = ParakeetTranscriber(model_dir=self.tmp, fetch=False)
        result = voice.transcribe_bytes(b"", "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("empty", result["error"])
        result = voice.transcribe_bytes(b"x" * (25 * 1024 * 1024 + 1), "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("too long", result["error"])
        self.assertFalse(voice.status()["ok"])
        self.assertEqual(voice.status()["backend"], "parakeet")

    def test_a_missing_model_names_the_folder(self) -> None:
        voice = ParakeetTranscriber(model_dir=os.path.join(self.tmp, "missing"), fetch=False)
        self.assertFalse(voice.status()["ok"])
        result = voice.transcribe_bytes(b"RIFFfake", "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("not found", result["error"])

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required to prepare audio")
    def test_a_decoded_clip_becomes_text(self) -> None:
        def decode(samples, rate):
            self.assertGreater(len(samples), 0)
            self.assertEqual(rate, 16000)
            return "I pry the crate open."

        voice = ParakeetTranscriber(decode=decode, fetch=False)
        result = voice.transcribe_bytes(_tone(), "audio/wav")
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["text"], "I pry the crate open.")
        self.assertIn("ms", result)
        self.assertEqual(voice.status()["model"], "Parakeet Unified English 0.6B")

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required to prepare audio")
    def test_silence_is_not_a_transcript(self) -> None:
        voice = ParakeetTranscriber(decode=lambda samples, rate: "  ", fetch=False)
        result = voice.transcribe_bytes(_tone(), "audio/wav")
        self.assertFalse(result["ok"])
        self.assertIn("heard nothing", result["error"])

    def test_archive_install_keeps_only_the_model_files(self) -> None:
        archive = os.path.join(self.tmp, "model.tar.bz2")
        dest = os.path.join(self.tmp, "out")
        with tarfile.open(archive, "w:bz2") as bundle:
            for name in ("encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"):
                payload = os.path.join(self.tmp, name)
                with open(payload, "wb") as handle:
                    handle.write(b"model-bytes")
                info = tarfile.TarInfo(name=f"sherpa-onnx-nemo-parakeet/{name}")
                info.size = os.path.getsize(payload)
                with open(payload, "rb") as handle:
                    bundle.addfile(info, handle)
            note = os.path.join(self.tmp, "readme.md")
            with open(note, "wb") as handle:
                handle.write(b"not a weight")
            info = tarfile.TarInfo(name="sherpa-onnx-nemo-parakeet/readme.md")
            info.size = os.path.getsize(note)
            with open(note, "rb") as handle:
                bundle.addfile(info, handle)
        install_archive(archive, dest)
        self.assertTrue(model_ready(dest))
        self.assertFalse(os.path.exists(os.path.join(dest, "readme.md")))

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required to prepare audio")
    def test_status_names_parakeet_when_decoding_is_injected(self) -> None:
        status = ParakeetTranscriber(decode=lambda samples, rate: "ready", fetch=False).status()
        self.assertEqual(status["backend"], "parakeet")
        self.assertIn("Parakeet", status["model"])
        self.assertTrue(status["ok"])


def _tone() -> bytes:
    buf = io.BytesIO()
    with wave.open(buf, "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(16000)
        handle.writeframes(b"\x00\x00" * 1600)
    return buf.getvalue()


if __name__ == "__main__":
    unittest.main()
