#!/usr/bin/env python3
"""Replace the dock bed with seamless water + quiet dock creak layers."""
from __future__ import annotations

import json
import os
import re
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
AUDIO = ROOT / "scenarios" / "nightmare_dicebound.audio"
ENV = ROOT / ".env"


def load_env() -> None:
    if not ENV.is_file():
        return
    for raw in ENV.read_text().splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, _, v = line.partition("=")
        os.environ.setdefault(k.strip(), v.strip().strip("'").strip('"'))


def save_tokens(access: str, refresh: str) -> None:
    text = ENV.read_text() if ENV.is_file() else ""
    for key, val in (("FREESOUND_ACCESS_TOKEN", access), ("FREESOUND_REFRESH_TOKEN", refresh)):
        if not val:
            continue
        pat = re.compile(rf"^{re.escape(key)}=.*$", re.M)
        line = f"{key}={val}"
        text = pat.sub(line, text) if pat.search(text) else text.rstrip() + f"\n{line}\n"
        os.environ[key] = val
    ENV.write_text(text)


def refresh_bearer() -> str:
    data = urllib.parse.urlencode({
        "client_id": os.environ["FREESOUND_CLIENT_ID"],
        "grant_type": "refresh_token",
        "refresh_token": os.environ["FREESOUND_REFRESH_TOKEN"],
    }).encode()
    req = urllib.request.Request(
        "https://freesound.org/apiv2/oauth2/access_token/",
        data=data,
        headers={"Content-Type": "application/x-www-form-urlencoded"},
    )
    tok = json.loads(urllib.request.urlopen(req, timeout=60).read())
    save_tokens(tok["access_token"], tok.get("refresh_token") or os.environ.get("FREESOUND_REFRESH_TOKEN", ""))
    return tok["access_token"]


def http_open(url: str, *, bearer: str | None = None, token: str | None = None):
    headers = {"User-Agent": "DungeonMasterPrototype/1.0"}
    if bearer:
        headers["Authorization"] = f"Bearer {bearer}"
    elif token:
        headers["Authorization"] = f"Token {token}"
    req = urllib.request.Request(url, headers=headers)
    try:
        return urllib.request.urlopen(req, timeout=300)
    except urllib.error.HTTPError as e:
        if e.code == 401 and bearer:
            bearer = refresh_bearer()
            headers["Authorization"] = f"Bearer {bearer}"
            return urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=300)
        if e.code == 429:
            time.sleep(25)
            return urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=300)
        raise


def duration(path: Path) -> float:
    out = subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "format=duration",
        "-of", "default=noprint_wrappers=1:nokey=1", str(path),
    ], text=True).strip()
    return float(out)


def encode_mp3(src: Path, dest: Path) -> None:
    subprocess.run([
        "ffmpeg", "-y", "-i", str(src),
        "-c:a", "libmp3lame", "-b:a", "192k", "-ac", "2", "-ar", "44100",
        str(dest),
    ], check=True, capture_output=True)


def seamless_crossfade(src: Path, dest: Path, cross: float = 1.0) -> None:
    """Join tail→head with acrossfade so loop energy does not dip to silence."""
    dur = duration(src)
    cross = min(cross, max(0.25, dur / 5))
    main_end = dur - cross
    # Keep full-level body; only the overlapped join is crossfaded.
    filt = (
        f"[0]atrim=0:{main_end:.4f},asetpts=PTS-STARTPTS[main];"
        f"[0]atrim={main_end:.4f}:{dur:.4f},asetpts=PTS-STARTPTS[tail];"
        f"[0]atrim=0:{cross:.4f},asetpts=PTS-STARTPTS[head];"
        f"[tail][head]acrossfade=d={cross:.4f}:c1=tri:c2=tri[join];"
        f"[main][join]concat=n=2:v=0:a=1[a]"
    )
    wav = dest.with_suffix(".tmp.wav")
    subprocess.run([
        "ffmpeg", "-y", "-i", str(src),
        "-filter_complex", filt, "-map", "[a]", str(wav),
    ], check=True, capture_output=True)
    encode_mp3(wav, dest)
    wav.unlink(missing_ok=True)


def fetch(sid: int, stem: str, *, force_seamless: bool) -> dict:
    token = os.environ["FREESOUND_API_KEY"]
    bearer = os.environ.get("FREESOUND_ACCESS_TOKEN") or refresh_bearer()
    meta = json.loads(http_open(
        f"https://freesound.org/apiv2/sounds/{sid}/?fields=id,name,type,download,license,username",
        token=token,
    ).read())
    print(f"download {sid} {meta['name']}", flush=True)
    time.sleep(1.5)
    raw = http_open(meta["download"], bearer=bearer).read()
    raw_path = AUDIO / f".raw-{stem}.{meta['type']}"
    raw_path.write_bytes(raw)
    mid = AUDIO / f".enc-{stem}.mp3"
    encode_mp3(raw_path, mid)
    out = AUDIO / f"{stem}.mp3"
    # Always build a constant-level join — never afade the whole bed out.
    seamless_crossfade(mid, out, cross=0.9 if not force_seamless else 0.6)
    raw_path.unlink(missing_ok=True)
    mid.unlink(missing_ok=True)
    print(f"  wrote {out.name} ({out.stat().st_size} bytes, {duration(out):.1f}s)", flush=True)
    return {
        "file": out.name,
        "id": sid,
        "name": meta["name"],
        "author": meta.get("username") or "unknown",
        "url": f"https://freesound.org/s/{sid}/",
        "license": "CC0 1.0",
        "source": "Freesound original (seamless crossfade join, no end-fade)",
        "filesize": out.stat().st_size,
    }


def main() -> int:
    load_env()
    AUDIO.mkdir(parents=True, exist_ok=True)
    # 260263 = dock/boat-launch water (no songbirds). 426310 = wood dock creak (not chain squeal).
    rows = {
        "dock-waves.mp3": fetch(260263, "dock-waves", force_seamless=True),
        "dock-creak.mp3": fetch(426310, "dock-creak", force_seamless=False),
    }
    credits_path = AUDIO / "CREDITS.json"
    credits = json.loads(credits_path.read_text()) if credits_path.is_file() else []
    by_file = {c["file"]: c for c in credits if isinstance(c, dict) and c.get("file")}
    by_file.pop("slipway-harbor.mp3", None)
    by_file.update(rows)
    credits = [by_file[k] for k in sorted(by_file)]
    credits_path.write_text(json.dumps(credits, indent=2) + "\n")
    lines = [
        "# Audio credits (Freesound CC0)\n",
        "Loops use a crossfade join at the seam so level does not dip before restart.\n\n",
    ]
    for c in credits:
        lines.append(
            f"- `{c['file']}` — \"{c['name']}\" by {c['author']} — {c['url']} — {c['license']}\n"
        )
    (AUDIO / "CREDITS.md").write_text("".join(lines))
    old = AUDIO / "slipway-harbor.mp3"
    if old.exists():
        old.unlink()
        print("removed slipway-harbor.mp3")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
