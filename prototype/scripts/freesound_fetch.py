#!/usr/bin/env python3
"""Fetch original Freesound loops into a scenario's ``.audio`` folder.

Token auth (FREESOUND_API_KEY) is enough for metadata. Downloading originals
requires an OAuth2 access token (``auth`` then ``fetch``).

Usage (from ``prototype/``):

  python scripts/freesound_fetch.py auth
  python scripts/freesound_fetch.py auth --code PASTE_CODE
  python scripts/freesound_fetch.py fetch scenarios/nightmare_dicebound.yaml
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_LOOP_BYTES = 24 * 1024 * 1024
API = "https://freesound.org/apiv2"
DEFAULT_REDIRECT = "https://freesound.org/home/app_permissions/permission_granted/"


def load_env() -> None:
    path = ROOT / ".env"
    if not path.is_file():
        return
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, _, val = line.partition("=")
        key = key.strip()
        val = val.strip().strip("'").strip('"')
        os.environ.setdefault(key, val)


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def pkce_pair() -> tuple[str, str]:
    verifier = b64url(secrets.token_bytes(32))
    challenge = b64url(hashlib.sha256(verifier.encode("ascii")).digest())
    return verifier, challenge


def env(name: str, default: str = "") -> str:
    return (os.environ.get(name) or default).strip()


def _save_env_tokens(access: str, refresh: str) -> None:
    path = ROOT / ".env"
    text = path.read_text(encoding="utf-8") if path.is_file() else ""
    for key, val in (
        ("FREESOUND_ACCESS_TOKEN", access),
        ("FREESOUND_REFRESH_TOKEN", refresh),
    ):
        pat = re.compile(rf"^{re.escape(key)}=.*$", re.M)
        line = f"{key}={val}"
        if pat.search(text):
            text = pat.sub(line, text)
        else:
            text = text.rstrip() + f"\n{line}\n"
        os.environ[key] = val
    path.write_text(text, encoding="utf-8")


def http_json(url: str, *, method: str = "GET", data: dict | None = None,
              token: str | None = None, bearer: str | None = None) -> dict:
    body = None
    headers = {"User-Agent": "DungeonMasterPrototype/1.0"}
    if data is not None:
        body = urllib.parse.urlencode(data).encode("utf-8")
        headers["Content-Type"] = "application/x-www-form-urlencoded"
    if bearer:
        headers["Authorization"] = f"Bearer {bearer}"
    elif token:
        headers["Authorization"] = f"Token {token}"
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        detail = e.read().decode("utf-8", "replace")
        raise SystemExit(f"HTTP {e.code} for {url}: {detail}") from e


def cmd_auth(args: argparse.Namespace) -> int:
    load_env()
    client_id = env("FREESOUND_CLIENT_ID")
    if not client_id:
        raise SystemExit("FREESOUND_CLIENT_ID missing in prototype/.env")
    redirect = env("FREESOUND_REDIRECT_URI", DEFAULT_REDIRECT)
    state_path = ROOT / "data" / "freesound_oauth.json"
    state_path.parent.mkdir(parents=True, exist_ok=True)

    if args.code:
        saved = json.loads(state_path.read_text()) if state_path.is_file() else {}
        verifier = saved.get("code_verifier") or ""
        if not verifier:
            raise SystemExit("no pending PKCE verifier — run auth without --code first")
        payload = http_json(
            f"{API}/oauth2/access_token/",
            method="POST",
            data={
                "client_id": client_id,
                "grant_type": "authorization_code",
                "code": args.code.strip(),
                "redirect_uri": redirect,
                "code_verifier": verifier,
            },
        )
        _save_env_tokens(payload["access_token"], payload.get("refresh_token") or "")
        print("OAuth tokens saved to prototype/.env")
        return 0

    verifier, challenge = pkce_pair()
    state = b64url(secrets.token_bytes(16))
    state_path.write_text(json.dumps({
        "code_verifier": verifier,
        "state": state,
        "redirect_uri": redirect,
    }, indent=2) + "\n")
    params = {
        "client_id": client_id,
        "response_type": "code",
        "redirect_uri": redirect,
        "code_challenge": challenge,
        "code_challenge_method": "S256",
        "state": state,
    }
    url = f"{API}/oauth2/authorize/?{urllib.parse.urlencode(params)}"
    print("Open this URL, click Authorize, then paste the code:\n")
    print(url)
    print(f"\nThen run:\n  python scripts/freesound_fetch.py auth --code PASTE_CODE")
    if args.open:
        subprocess.run(["open", url], check=False)
    return 0


def refresh_access() -> str:
    load_env()
    access = env("FREESOUND_ACCESS_TOKEN")
    refresh = env("FREESOUND_REFRESH_TOKEN")
    client_id = env("FREESOUND_CLIENT_ID")
    if access:
        return access
    if not refresh:
        raise SystemExit("no FREESOUND_ACCESS_TOKEN — run: python scripts/freesound_fetch.py auth")
    payload = http_json(
        f"{API}/oauth2/access_token/",
        method="POST",
        data={
            "client_id": client_id,
            "grant_type": "refresh_token",
            "refresh_token": refresh,
        },
    )
    _save_env_tokens(payload["access_token"], payload.get("refresh_token") or refresh)
    return payload["access_token"]


def download_bytes(url: str, bearer: str, *, retries: int = 6) -> bytes:
    delay = 8.0
    last_err: Exception | None = None
    for attempt in range(retries):
        req = urllib.request.Request(
            url,
            headers={
                "Authorization": f"Bearer {bearer}",
                "User-Agent": "DungeonMasterPrototype/1.0",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=300) as resp:
                return resp.read()
        except urllib.error.HTTPError as e:
            last_err = e
            if e.code not in (429, 500, 502, 503, 504):
                detail = e.read().decode("utf-8", "replace")
                raise SystemExit(f"HTTP {e.code} downloading {url}: {detail}") from e
            wait = delay * (attempt + 1)
            print(f"  rate-limited/http {e.code}; retry in {wait:.0f}s…", flush=True)
            time.sleep(wait)
    raise SystemExit(f"download failed after retries: {last_err}")


def compress_under_cap(src: Path, dest_stem: Path) -> Path:
    """Write a browser-friendly mp3 under the serve size cap.

    Always re-encodes so the on-disk extension matches the codec (raw wav
    must not be saved as ``.mp3``).
    """
    dest = dest_stem.with_suffix(".mp3")
    # High quality first; drop bitrate if the file is still too large.
    for bitrate in ("192k", "128k", "96k", "64k"):
        cmd = [
            "ffmpeg", "-y", "-i", str(src),
            "-c:a", "libmp3lame", "-b:a", bitrate,
            "-ac", "2", "-ar", "44100",
            str(dest),
        ]
        proc = subprocess.run(cmd, capture_output=True)
        if proc.returncode != 0:
            err = (proc.stderr or b"").decode("utf-8", "replace")[-400:]
            raise SystemExit(f"ffmpeg failed for {src.name}: {err}")
        if dest.stat().st_size <= MAX_LOOP_BYTES:
            return dest
    raise SystemExit(f"{dest.name} still over {MAX_LOOP_BYTES} bytes after compress")


def audio_dir_for(scenario: Path) -> Path:
    return scenario.with_suffix(".audio")


def cmd_fetch(args: argparse.Namespace) -> int:
    load_env()
    bearer = refresh_access()
    api_key = env("FREESOUND_API_KEY")
    scenario = Path(args.scenario)
    if not scenario.is_file():
        scenario = ROOT / args.scenario
    credits_path = audio_dir_for(scenario) / "CREDITS.json"
    if not credits_path.is_file():
        raise SystemExit(f"missing {credits_path}")
    credits = json.loads(credits_path.read_text())
    out_dir = audio_dir_for(scenario)
    out_dir.mkdir(parents=True, exist_ok=True)
    renamed: dict[str, str] = {}
    done_path = out_dir / ".oauth-fetched.json"
    done = set(json.loads(done_path.read_text())) if done_path.is_file() else set()

    def write_credits() -> None:
        credits_path.write_text(json.dumps(credits, indent=2) + "\n")
        lines = [
            "# Audio credits (Freesound CC0)\n",
            "Originals fetched via the Freesound API when possible; "
            "large files re-encoded under 24 MB.\n\n",
        ]
        for c in credits:
            lines.append(
                f"- `{c['file']}` — \"{c['name']}\" by {c['author']} — "
                f"{c['url']} — {c['license']}\n"
            )
        (out_dir / "CREDITS.md").write_text("".join(lines))
        done_path.write_text(json.dumps(sorted(done), indent=2) + "\n")

    for row in credits:
        sid = int(row["id"])
        stem = Path(row["file"]).stem
        if args.resume and stem in done:
            print(f"skip {stem} (already fetched)")
            continue
        meta = http_json(
            f"{API}/sounds/{sid}/?fields=id,name,type,filesize,download,license",
            token=api_key,
        )
        ext = str(meta.get("type") or "wav").lower()
        raw_path = out_dir / f".raw-{stem}.{ext}"
        print(f"download {sid} ({meta.get('name')}) → {stem} …", flush=True)
        time.sleep(2.0)  # be kind to Freesound rate limits
        raw = download_bytes(meta["download"], bearer)
        raw_path.write_bytes(raw)
        final = compress_under_cap(raw_path, out_dir / stem)
        raw_path.unlink(missing_ok=True)
        # Drop stale siblings (preview mp3 / mislabeled wav / ogg attempts).
        for old in out_dir.glob(f"{stem}.*"):
            if old.name.startswith(".") or old == final:
                continue
            if old.suffix.lower() in {".mp3", ".ogg", ".wav", ".flac", ".m4a"}:
                old.unlink(missing_ok=True)
        if final.name != row["file"]:
            renamed[row["file"]] = final.name
            row["file"] = final.name
        row["source"] = "Freesound original (OAuth download → mp3)"
        row["filesize"] = final.stat().st_size
        done.add(stem)
        write_credits()
        print(f"  wrote {final.name} ({final.stat().st_size} bytes)")

    if renamed and args.rewrite_yaml:
        yaml_path = scenario
        text = yaml_path.read_text(encoding="utf-8")
        for old, new in renamed.items():
            text = text.replace(old, new)
        yaml_path.write_text(text, encoding="utf-8")
        print(f"updated filenames in {yaml_path.name}: {renamed}")
    elif renamed:
        print("filename changes (pass --rewrite-yaml to apply):", renamed)
    return 0


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    a = sub.add_parser("auth", help="start or finish OAuth2 login")
    a.add_argument("--code", help="authorization code from the redirect page")
    a.add_argument("--open", action="store_true", help="open the authorize URL")
    a.set_defaults(func=cmd_auth)

    f = sub.add_parser("fetch", help="download originals listed in CREDITS.json")
    f.add_argument("scenario", nargs="?", default="scenarios/nightmare_dicebound.yaml")
    f.add_argument("--rewrite-yaml", action="store_true",
                   help="rewrite ambience/music/footstep filenames if extensions change")
    f.add_argument("--resume", action="store_true",
                   help="skip files already marked as OAuth originals in CREDITS.json")
    f.set_defaults(func=cmd_fetch)

    args = p.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
