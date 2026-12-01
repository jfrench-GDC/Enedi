"""Speech to text through the local Hex app (Parakeet).

The phone records a clip and posts the bytes here. This module converts the clip
to the 16 kHz mono WAV that Hex expects, then runs Hex's own file-transcription
command against the *running* app:

    /Applications/Hex.app/Contents/MacOS/hex transcribe <wav> --json

Nothing leaves the machine and no speech model is loaded into this process — Hex
already owns Parakeet, so we borrow it. That keeps the server thin and makes the
phone's mic an input method, not a second brain.

The command requires Hex's ``transcribe-files`` lab. Enable it once with::

    hex labs on transcribe-files
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

DEFAULT_HEX = "/Applications/Hex.app/Contents/MacOS/hex"
MAX_AUDIO_BYTES = 25 * 1024 * 1024  # ~5 minutes of phone audio
MAX_SECONDS = 300


def _run(cmd: list[str], timeout: float) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd, capture_output=True, text=True, timeout=timeout, check=False,
    )


class VoiceError(Exception):
    """A transcribe request that cannot be honoured."""


class HexTranscriber:
    """Transcribe phone audio with the local Hex/Parakeet installation."""

    def __init__(self, hex_cli: str | None = None, timeout: float = 120.0):
        self.hex_cli = hex_cli or os.environ.get("DM_HEX_CLI") or DEFAULT_HEX
        self.timeout = timeout

    # -- discovery -------------------------------------------------------- #
    def _available(self) -> bool:
        return bool(self.hex_cli) and Path(self.hex_cli).exists()

    def status(self) -> dict:
        """What the phone needs to know before it offers the mic."""
        ffmpeg = shutil.which("ffmpeg")
        available = self._available()
        detail = "Hex and ffmpeg are ready."
        if not available:
            detail = f"Hex was not found at {self.hex_cli}."
        elif not ffmpeg:
            detail = "ffmpeg is required to prepare audio for Hex."
        return {
            "ok": available and bool(ffmpeg),
            "backend": "hex",
            "model": "Parakeet (via Hex)",
            "hex": self.hex_cli,
            "ffmpeg": ffmpeg or "",
            "detail": detail,
        }

    # -- transcription ---------------------------------------------------- #
    def _to_wav(self, raw: bytes, workdir: str, suffix: str) -> str:
        source = os.path.join(workdir, "clip-src" + suffix)
        with open(source, "wb") as fh:
            fh.write(raw)
        wav = os.path.join(workdir, "clip-16k.wav")
        ffmpeg = shutil.which("ffmpeg")
        if not ffmpeg:
            raise VoiceError("ffmpeg is not installed on the host")
        proc = _run(
            [
                ffmpeg, "-nostdin", "-y", "-i", source,
                "-t", str(MAX_SECONDS),
                "-ar", "16000", "-ac", "1", "-f", "wav", wav,
            ],
            timeout=60,
        )
        if proc.returncode != 0 or not os.path.exists(wav):
            tail = (proc.stderr or "").strip().splitlines()[-1:] or ["unknown error"]
            raise VoiceError(f"could not read that recording ({tail[0]})")
        return wav

    def transcribe_bytes(self, raw: bytes, content_type: str = "") -> dict:
        """Return ``{"ok": True, "text": ...}`` or ``{"ok": False, "error": ...}``.

        This never raises for bad input; the caller turns the result into a JSON
        reply. A genuinely unexpected failure is still reported as a failed
        result rather than a 500.
        """
        if not raw:
            return {"ok": False, "error": "the recording was empty"}
        if len(raw) > MAX_AUDIO_BYTES:
            return {"ok": False, "error": "that recording is too long (5 minutes max)"}
        if not self._available():
            return {
                "ok": False,
                "error": "Hex is not available on the host. Open Hex, then try again.",
            }
        suffix = ".webm"
        ctype = (content_type or "").lower()
        if "wav" in ctype:
            suffix = ".wav"
        elif "mp4" in ctype or "m4a" in ctype or "aac" in ctype:
            suffix = ".m4a"
        elif "ogg" in ctype:
            suffix = ".ogg"

        started = time.monotonic()
        try:
            with tempfile.TemporaryDirectory(prefix="dm-voice-") as workdir:
                wav = self._to_wav(raw, workdir, suffix)
                proc = _run(
                    [self.hex_cli, "transcribe", wav, "--json"],
                    timeout=self.timeout,
                )
        except VoiceError as e:
            return {"ok": False, "error": str(e)}
        except subprocess.TimeoutExpired:
            return {"ok": False, "error": "Hex took too long to transcribe that"}
        except OSError as e:
            return {"ok": False, "error": f"could not run Hex: {e}"}

        elapsed = round((time.monotonic() - started) * 1000)
        if proc.returncode != 0:
            message = (proc.stderr or proc.stdout or "").strip().splitlines()
            hint = message[-1] if message else "Hex could not transcribe that"
            if "transcribe-files" in hint:
                hint = ("Hex file transcription is off. Run "
                        "`hex labs on transcribe-files` on the host.")
            return {"ok": False, "error": hint}

        text = ""
        try:
            reply = json.loads(proc.stdout or "{}")
            text = str(reply.get("text") or "").strip()
        except json.JSONDecodeError:
            # Older Hex builds print plain text rather than JSON.
            text = (proc.stdout or "").strip()
        if not text:
            return {"ok": False, "error": "Hex heard nothing in that recording"}
        return {"ok": True, "text": text, "ms": elapsed}


_singleton: HexTranscriber | None = None


def get_transcriber() -> HexTranscriber:
    global _singleton
    if _singleton is None:
        _singleton = HexTranscriber()
    return _singleton
