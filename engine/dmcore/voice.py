"""Local speech to text with NVIDIA Parakeet Unified English.

The desk or a phone records a clip. This module turns it into 16 kHz mono WAV
and runs the non-streaming sherpa-onnx build of Parakeet Unified English 0.6B
on this machine. Hex is not involved. Nothing is sent to a cloud recogniser.

The weights are not in the repository. The first dictation downloads the int8
model (about 650 MB) into the user cache on Windows, macOS, and Linux, unless
``DM_PARAKEET_DIR`` already points at a directory that contains:

    encoder.int8.onnx  decoder.int8.onnx  joiner.int8.onnx  tokens.txt
"""

from __future__ import annotations

import array
import json
import os
import shutil
import sys
import tarfile
import tempfile
import threading
import time
import urllib.request
from pathlib import Path


def _voice(op: str, **fields):
    try:
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "voice_call", None)
    if not callable(call):
        return None
    return json.loads(call(json.dumps({"op": op, **fields})))

MODEL_NAME = "Parakeet Unified English 0.6B"
MODEL_DIRNAME = "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming"
MODEL_URL = (
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/"
    f"{MODEL_DIRNAME}.tar.bz2"
)
MODEL_FILES = (
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
)
# Some releases of the model keep the encoder's numbers in a file beside it. The
# encoder cannot load without that file, so it is installed when present.
MODEL_COMPANIONS = ("encoder.int8.weights",)
MAX_AUDIO_BYTES = 25 * 1024 * 1024  # ~5 minutes of phone audio
MAX_SECONDS = 300

_singleton: ParakeetTranscriber | None = None


class VoiceError(Exception):
    """A transcribe request that cannot be honoured."""


def cache_dir() -> Path:
    """Where the ONNX files live. ``DM_PARAKEET_DIR`` wins."""
    override = os.environ.get("DM_PARAKEET_DIR")
    if override:
        return Path(override)
    return default_cache(sys.platform, Path.home(), os.environ)


def default_cache(platform: str, home: Path, env: dict[str, str]) -> Path:
    """Platform cache for the weights. Same model on Windows and macOS."""
    report = _voice("default_cache", platform=platform, home=str(home), env=dict(env))
    if report is not None and report.get("path"):
        return Path(report["path"])
    folder = Path("DungeonMaster") / "parakeet" / MODEL_DIRNAME
    if platform == "win32":
        root = env.get("LOCALAPPDATA") or env.get("APPDATA")
        if root:
            return Path(root) / folder
        return home / "AppData" / "Local" / folder
    if platform == "darwin":
        return home / "Library" / "Caches" / folder
    root = env.get("XDG_CACHE_HOME") or str(home / ".cache")
    return Path(root) / "dungeonmaster" / "parakeet" / MODEL_DIRNAME


def model_ready(directory: str | Path) -> bool:
    directory = Path(directory)
    report = _voice("model_ready", dir=str(directory))
    if report is not None:
        return bool(report.get("ready"))
    return all((directory / name).is_file() and (directory / name).stat().st_size > 0 for name in MODEL_FILES)


def install_archive(archive: str | Path, dest: str | Path) -> None:
    """Copy the four model files out of a sherpa-onnx tar.bz2."""
    report = _voice("install_archive", archive=str(archive), dest=str(dest))
    if report is not None:
        if not report.get("ok"):
            raise VoiceError(str(report.get("error") or "archive install failed"))
        return
    archive = Path(archive)
    dest = Path(dest)
    dest.mkdir(parents=True, exist_ok=True)
    found: set[str] = set()
    with tarfile.open(archive, "r:bz2") as bundle:
        for member in bundle.getmembers():
            if not member.isfile():
                continue
            name = Path(member.name).name
            if name not in MODEL_FILES + MODEL_COMPANIONS or name in found:
                continue
            source = bundle.extractfile(member)
            if source is None:
                continue
            target = dest / name
            temporary = target.with_suffix(target.suffix + ".partial")
            with temporary.open("wb") as out:
                shutil.copyfileobj(source, out)
            temporary.replace(target)
            found.add(name)
    missing = [name for name in MODEL_FILES if name not in found]
    if missing:
        raise VoiceError(
            "The Parakeet download did not contain " + ", ".join(missing) + "."
        )


def _sherpa():
    try:
        import sherpa_onnx
    except ImportError:
        return None
    return sherpa_onnx


class ParakeetTranscriber:
    """Transcribe a clip with Parakeet on this computer."""

    def __init__(
        self,
        model_dir: str | Path | None = None,
        decode=None,
        fetch: bool | None = None,
        timeout: float = 180.0,
    ):
        self.model_dir = Path(model_dir) if model_dir else None
        self._decode = decode
        self.timeout = timeout
        if fetch is None:
            fetch = self.model_dir is None and not os.environ.get("DM_PARAKEET_DIR")
        self.fetch = fetch
        self._recognizer = None
        self._lock = threading.RLock()

    def directory(self) -> Path:
        return self.model_dir if self.model_dir is not None else cache_dir()

    def status(self) -> dict:
        """What the desk shows before it offers the microphone."""
        ffmpeg = shutil.which("ffmpeg") or ""
        report = _voice(
            "status",
            dir=str(self.directory()),
            ffmpeg=ffmpeg,
            decode_injected=self._decode is not None,
            fetch=self.fetch,
        )
        if report is not None:
            if self._decode is None and _sherpa() is None and ffmpeg:
                report = dict(report)
                report["ok"] = False
                report["detail"] = "Dictation isn't installed in this copy of Enedi."
            return report
        detail = f"{MODEL_NAME} is ready."
        ready = True
        if self._decode is None:
            if not ffmpeg:
                ready = False
                detail = "ffmpeg is required to prepare audio for Parakeet."
            elif _sherpa() is None:
                ready = False
                detail = "Dictation isn't installed in this copy of Enedi."
            elif not model_ready(self.directory()):
                ready = False
                if self.fetch:
                    detail = (
                        f"{MODEL_NAME} is not downloaded yet. "
                        "The first dictation downloads it (about 650 MB) and keeps it on this Mac or PC."
                    )
                else:
                    detail = f"Parakeet files were not found in {self.directory()}."
        elif not ffmpeg:
            ready = False
            detail = "ffmpeg is required to prepare audio for Parakeet."
        return {
            "ok": ready,
            "backend": "parakeet",
            "model": MODEL_NAME,
            "model_dir": str(self.directory()),
            "ffmpeg": ffmpeg,
            "detail": detail,
        }

    def transcribe_bytes(self, raw: bytes, content_type: str = "") -> dict:
        """Return ``{"ok": True, "text": ...}`` or ``{"ok": False, "error": ...}``."""
        import base64
        refused = _voice("refuse_clip", data_b64=base64.b64encode(raw or b"").decode("ascii"))
        if refused is not None and not refused.get("ok"):
            return {"ok": False, "error": refused.get("error")}
        if refused is None:
            if not raw:
                return {"ok": False, "error": "the recording was empty"}
            if len(raw) > MAX_AUDIO_BYTES:
                return {"ok": False, "error": "that recording is too long (5 minutes max)"}
        suffix = _suffix(content_type)
        started = time.monotonic()
        try:
            if self._decode is None:
                with self._lock:
                    self._recognizer_locked()
            with tempfile.TemporaryDirectory(prefix="dm-voice-") as workdir:
                wav = self._to_wav(raw, workdir, suffix)
                samples, rate = _read_wav(wav)
                if not samples:
                    return {"ok": False, "error": "Parakeet heard nothing in that recording"}
                text = self._transcribe(samples, rate)
        except VoiceError as exc:
            return {"ok": False, "error": str(exc)}
        except Exception as exc:
            return {"ok": False, "error": f"Parakeet could not transcribe that: {exc}"}

        elapsed = round((time.monotonic() - started) * 1000)
        finished = _voice("finish", text=text or "")
        if finished is not None:
            if not finished.get("ok"):
                return {"ok": False, "error": finished.get("error")}
            return {"ok": True, "text": finished.get("text"), "ms": elapsed}
        text = (text or "").strip()
        if not text:
            return {"ok": False, "error": "Parakeet heard nothing in that recording"}
        return {"ok": True, "text": text, "ms": elapsed}

    def _transcribe(self, samples: list[float], rate: int) -> str:
        with self._lock:
            if self._decode is not None:
                return str(self._decode(samples, rate) or "")
            recognizer = self._recognizer_locked()
            stream = recognizer.create_stream()
            stream.accept_waveform(rate, samples)
            recognizer.decode_stream(stream)
            return str(getattr(stream.result, "text", "") or "")

    def _recognizer_locked(self):
        if self._recognizer is not None:
            return self._recognizer
        directory = self.directory()
        if not model_ready(directory):
            if not self.fetch:
                raise VoiceError(f"Parakeet files were not found in {directory}.")
            self._download(directory)
        sherpa = _sherpa()
        if sherpa is None:
            raise VoiceError("Dictation isn't installed in this copy of Enedi.")
        threads = max(1, min(4, os.cpu_count() or 1))
        self._recognizer = sherpa.OfflineRecognizer.from_transducer(
            encoder=str(directory / "encoder.int8.onnx"),
            decoder=str(directory / "decoder.int8.onnx"),
            joiner=str(directory / "joiner.int8.onnx"),
            tokens=str(directory / "tokens.txt"),
            num_threads=threads,
            sample_rate=16000,
            feature_dim=80,
            decoding_method="greedy_search",
            model_type="nemo_transducer",
            provider="cpu",
        )
        return self._recognizer

    def _download(self, directory: Path) -> None:
        directory.parent.mkdir(parents=True, exist_ok=True)
        handle = tempfile.NamedTemporaryFile(prefix="parakeet-", suffix=".tar.bz2", delete=False)
        archive = Path(handle.name)
        handle.close()
        staging = directory.with_name(directory.name + ".partial")
        try:
            urllib.request.urlretrieve(MODEL_URL, archive)
            if staging.exists():
                shutil.rmtree(staging)
            install_archive(archive, staging)
            if directory.exists():
                shutil.rmtree(directory)
            staging.rename(directory)
        except VoiceError:
            raise
        except Exception as exc:
            raise VoiceError(f"Could not download Parakeet: {exc}") from exc
        finally:
            archive.unlink(missing_ok=True)
            if staging.exists() and not model_ready(directory):
                shutil.rmtree(staging, ignore_errors=True)

    def _to_wav(self, raw: bytes, workdir: str, suffix: str) -> str:
        source = os.path.join(workdir, "clip-src" + suffix)
        with open(source, "wb") as handle:
            handle.write(raw)
        wav = os.path.join(workdir, "clip-16k.wav")
        ffmpeg = shutil.which("ffmpeg")
        if not ffmpeg:
            raise VoiceError("ffmpeg is not installed")
        import subprocess

        proc = subprocess.run(
            [
                ffmpeg, "-nostdin", "-y", "-i", source,
                "-t", str(MAX_SECONDS),
                "-ar", "16000", "-ac", "1", "-f", "wav", wav,
            ],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        if proc.returncode != 0 or not os.path.exists(wav):
            tail = (proc.stderr or "").strip().splitlines()[-1:] or ["unknown error"]
            raise VoiceError(f"could not read that recording ({tail[0]})")
        return wav


def _suffix(content_type: str) -> str:
    ctype = (content_type or "").lower()
    if "wav" in ctype:
        return ".wav"
    if "mp4" in ctype or "m4a" in ctype or "aac" in ctype:
        return ".m4a"
    if "ogg" in ctype:
        return ".ogg"
    return ".webm"


def _read_wav(path: str) -> tuple[list[float], int]:
    import wave

    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        rate = handle.getframerate()
        frames = handle.readframes(handle.getnframes())
    if width != 2 or channels < 1 or rate <= 0:
        raise VoiceError("could not read that recording (unexpected WAV layout)")
    pcm = array.array("h")
    pcm.frombytes(frames)
    if sys.byteorder == "big":
        pcm.byteswap()
    if channels > 1:
        mixed = array.array("h")
        for index in range(0, len(pcm) - channels + 1, channels):
            mixed.append(sum(pcm[index:index + channels]) // channels)
        pcm = mixed
    return [sample / 32768.0 for sample in pcm], rate


def get_transcriber() -> ParakeetTranscriber:
    global _singleton
    if _singleton is None:
        _singleton = ParakeetTranscriber()
    return _singleton
