"""Pack Import: Drive/local folders → review queue → scenario + kit + assets.

Designers paste a Google Drive folder id/URL (or a local pack path). Files stage
under ``data/pack-import/<session>/``. Heuristics + optional AI PDF parsing build
a review queue; commit creates a scenario YAML, copies media, and upserts kit.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import uuid
from pathlib import Path
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlparse
from urllib.request import Request, urlopen

from dmcore import author, kit as kits, paths
from dmcore.systems import profile_for, save_profile

IMAGE_EXT = {".png", ".jpg", ".jpeg", ".webp", ".gif"}
AUDIO_EXT = {".ogg", ".mp3", ".wav", ".m4a", ".aac", ".flac", ".webm"}
DOC_EXT = {".pdf", ".txt", ".md", ".html", ".docx"}
FOLDER_RE = re.compile(r"/folders/([a-zA-Z0-9_-]+)")
ID_RE = re.compile(r"^[a-zA-Z0-9_-]{10,}$")
# Neutral scaffold ids used only when a pack has no authored places yet.
STUB_START = "start"
STUB_HUB = "hub"
DEFAULT_RULESET = "ember-lite"
# English particles glued into run-on PDF stems (any pack, not a specific title).
_STEM_PARTICLES = (
    ("ofthe", " of the "),
    ("andthe", " and the "),
    ("inthe", " in the "),
    ("tothe", " to the "),
    ("fromthe", " from the "),
)


def staging_root() -> Path:
    root = paths.data_dir() / "pack-import"
    root.mkdir(parents=True, exist_ok=True)
    return root


STALE_STAGING_SECONDS = 2 * 24 * 3600


def prune_staging(now: float | None = None) -> list[str]:
    """Drop committed staging sessions, and any left untouched for two days."""
    import time

    now = time.time() if now is None else now
    removed = []
    for stage in staging_root().iterdir():
        if not stage.is_dir():
            continue
        committed = (stage / "committed").exists()
        try:
            age = now - max(p.stat().st_mtime for p in [stage, *stage.glob("*.json")])
        except (OSError, ValueError):
            continue
        if committed or age > STALE_STAGING_SECONDS:
            shutil.rmtree(stage, ignore_errors=True)
            removed.append(stage.name)
    return removed


def parse_folder_id(raw: str) -> str:
    text = (raw or "").strip()
    if not text:
        raise ValueError("Paste a Google Drive folder link or id.")
    match = FOLDER_RE.search(text)
    if match:
        return match.group(1)
    parsed = urlparse(text)
    if parsed.query:
        qs = parse_qs(parsed.query)
        if qs.get("id"):
            return qs["id"][0]
    if ID_RE.match(text) and "://" not in text and "/" not in text:
        return text
    raise ValueError("Could not read a Drive folder id from that link.")


def drive_token(explicit: str | None = None) -> str:
    token = (explicit or "").strip() or os.environ.get("GOOGLE_DRIVE_TOKEN", "").strip()
    if token:
        return token
    settings = paths.data_dir() / "studio-settings.json"
    if settings.is_file():
        try:
            body = json.loads(settings.read_text(encoding="utf-8"))
            token = str(body.get("google_drive_token") or "").strip()
            if token:
                return token
        except (OSError, TypeError, ValueError, json.JSONDecodeError):
            pass
    return ""


def _drive_get(url: str, token: str) -> dict | list:
    req = Request(url, headers={"Authorization": f"Bearer {token}"})
    try:
        with urlopen(req, timeout=60) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except HTTPError as err:
        detail = err.read().decode("utf-8", errors="replace")[:240]
        raise ValueError(f"Drive request failed ({err.code}): {detail}") from err
    except URLError as err:
        raise ValueError(f"Drive unreachable: {err}") from err


def list_drive_folder(folder_id: str, token: str | None = None) -> list[dict[str, Any]]:
    """Flat recursive listing of files under a Drive folder (relative paths)."""
    access = drive_token(token)
    if not access:
        raise ValueError(
            "Connect Google Drive in Account (paste an OAuth access token), "
            "or set GOOGLE_DRIVE_TOKEN."
        )
    out: list[dict[str, Any]] = []

    def walk(parent: str, prefix: str) -> None:
        page = None
        while True:
            q = (
                f"'{parent}' in parents and trashed=false"
            )
            url = (
                "https://www.googleapis.com/drive/v3/files"
                f"?q={requests_quote(q)}&fields=nextPageToken,files(id,name,mimeType,size)"
                "&pageSize=100&supportsAllDrives=true&includeItemsFromAllDrives=true"
            )
            if page:
                url += f"&pageToken={page}"
            body = _drive_get(url, access)
            assert isinstance(body, dict)
            for row in body.get("files") or []:
                name = str(row.get("name") or "file")
                mime = str(row.get("mimeType") or "")
                rel = f"{prefix}/{name}" if prefix else name
                if mime == "application/vnd.google-apps.folder":
                    walk(str(row["id"]), rel)
                else:
                    out.append({
                        "id": row.get("id"),
                        "name": name,
                        "path": rel.replace("\\", "/"),
                        "mime": mime,
                        "size": int(row.get("size") or 0),
                    })
            page = body.get("nextPageToken")
            if not page:
                break

    walk(folder_id, "")
    return out


def requests_quote(value: str) -> str:
    from urllib.parse import quote
    return quote(value, safe="")


def download_drive_file(file_id: str, dest: Path, token: str | None = None) -> Path:
    access = drive_token(token)
    if not access:
        raise ValueError("Google Drive token required to download.")
    dest.parent.mkdir(parents=True, exist_ok=True)
    url = (
        f"https://www.googleapis.com/drive/v3/files/{file_id}"
        "?alt=media&supportsAllDrives=true"
    )
    req = Request(url, headers={"Authorization": f"Bearer {access}"})
    with urlopen(req, timeout=120) as resp, open(dest, "wb") as fh:
        shutil.copyfileobj(resp, fh)
    return dest


def list_local_folder(root: Path) -> list[dict[str, Any]]:
    """List files under a pack folder, or a single PDF/doc as a one-file pack."""
    root = root.expanduser().resolve()
    if root.is_file():
        return [{
            "id": root.name,
            "name": root.name,
            "path": root.name,
            "mime": "",
            "size": root.stat().st_size,
            "local": str(root),
        }]
    if not root.is_dir():
        raise ValueError(f"Not a folder or file: {root}")
    out = []
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(root).as_posix()
        out.append({
            "id": rel,
            "name": path.name,
            "path": rel,
            "mime": "",
            "size": path.stat().st_size,
            "local": str(path),
        })
    return out


# Review-queue remap targets (action, default kind).
REMAP_CHOICES: list[tuple[str, str]] = [
    ("asset", "art"),
    ("location", "locations"),
    ("kit", "items"),
    ("kit", "enemies"),
    ("kit", "npcs"),
    ("kit", "spells"),
    ("kit", "species"),
    ("kit", "puzzles"),
    ("puzzle", "puzzles"),
    ("fact", "facts"),
    ("pdf", "scenario"),
    ("doc", "docs"),
]


def remap_row(row: dict[str, Any], *, action: str, kind: str = "") -> dict[str, Any]:
    """Apply a designer remap to one review row."""
    action = (action or "").strip().lower() or str(row.get("action") or "doc")
    kind = (kind or "").strip().lower()
    if not kind:
        for act, default_kind in REMAP_CHOICES:
            if act == action:
                kind = default_kind
                break
        kind = kind or "docs"
    row = dict(row)
    row["action"] = action
    row["kind"] = kind
    row["selected"] = True
    row["status"] = "remapped"
    return row


def cycle_remap(row: dict[str, Any]) -> dict[str, Any]:
    """Advance a row to the next remap choice."""
    current = (str(row.get("action") or ""), str(row.get("kind") or ""))
    idx = 0
    for i, pair in enumerate(REMAP_CHOICES):
        if pair == current or (pair[0] == current[0] and not current[1]):
            idx = (i + 1) % len(REMAP_CHOICES)
            break
    else:
        idx = 0
    action, kind = REMAP_CHOICES[idx]
    return remap_row(row, action=action, kind=kind)


def classify_path(rel: str) -> dict[str, Any]:
    """Heuristic mapping from relative path → review action."""
    parts = [p for p in rel.replace("\\", "/").split("/") if p]
    name = parts[-1] if parts else rel
    stem = Path(name).stem
    ext = Path(name).suffix.lower()
    folder = parts[0].lower() if len(parts) > 1 else ""
    joined = "/".join(p.lower() for p in parts)

    action = "doc"
    kind = "facts"
    confidence = 0.55
    label = stem.replace("-", " ").replace("_", " ").strip() or name

    if ext in IMAGE_EXT:
        action = "asset"
        kind = "art"
        confidence = 0.85
        if "portrait" in joined or "npc" in joined:
            kind = "portraits"
        if folder in ("maps", "map") or "map" in joined:
            action = "location"
            kind = "locations"
            confidence = 0.8
        elif folder in ("magic items", "magic-items", "items") or "magic item" in joined:
            action = "kit"
            kind = "items"
            confidence = 0.8
        elif "monster" in joined or "enemy" in joined:
            action = "kit"
            kind = "enemies"
            confidence = 0.75
    elif ext in AUDIO_EXT:
        action = "asset"
        kind = "audio"
        confidence = 0.85
        if "puzzle" in joined or "music" in folder:
            action = "puzzle"
            kind = "puzzles"
            confidence = 0.7
    elif ext in DOC_EXT or not ext:
        if folder in ("magic items", "magic-items", "items") or "magic item" in joined:
            action = "kit"
            kind = "items"
            confidence = 0.75
        elif "variant" in joined or "species" in joined or "race" in joined:
            action = "kit"
            kind = "species"
            confidence = 0.7
        elif "spell" in joined:
            action = "kit"
            kind = "spells"
            confidence = 0.7
        elif folder in ("maps", "map"):
            action = "location"
            kind = "locations"
            confidence = 0.65
        elif "letter" in joined or "handout" in joined:
            action = "fact"
            kind = "facts"
            confidence = 0.7
        elif "puzzle" in joined:
            action = "puzzle"
            kind = "puzzles"
            confidence = 0.7
        elif ext == ".pdf":
            action = "pdf"
            kind = "scenario"
            confidence = 0.9
        else:
            action = "doc"
            kind = "docs"
            confidence = 0.5

    if folder in ("artwork", "art", "images", "portraits"):
        if ext in IMAGE_EXT:
            action = "asset"
            kind = "portraits" if "portrait" in folder else "art"
            confidence = max(confidence, 0.9)

    return {
        "action": action,
        "kind": kind,
        "label": label.title() if label == label.lower() else label,
        "confidence": confidence,
        "slug": kits.slug(stem) or kits.slug(label) or "entry",
    }


def build_queue_from_listing(
    files: list[dict[str, Any]],
    *,
    session: str,
    ruleset: str = DEFAULT_RULESET,
) -> dict[str, Any]:
    rows = []
    for index, file in enumerate(files):
        rel = str(file.get("path") or file.get("name") or f"file-{index}")
        mapped = classify_path(rel)
        row_id = f"row-{index + 1}-{mapped['slug']}"[:60]
        rows.append({
            "id": row_id,
            "source": rel,
            "drive_id": file.get("id"),
            "local": file.get("local"),
            "action": mapped["action"],
            "kind": mapped["kind"],
            "label": mapped["label"],
            "slug": mapped["slug"],
            "confidence": mapped["confidence"],
            "selected": mapped["confidence"] >= 0.6,
            "payload": {},
            "issues": [],
            "status": "ready",
        })
    return {
        "session": session,
        "ruleset": ruleset,
        "rows": rows,
        "ops": [],
        "kit": {"kinds": [], "tables": {}},
        "title": "",
        "scenario_id": "",
    }


def extract_pdf_text(path: Path, *, max_chars: int = 120_000) -> str:
    """Best-effort PDF text. Uses pypdf when installed; else empty with note."""
    try:
        from pypdf import PdfReader  # type: ignore
    except ImportError:
        try:
            from PyPDF2 import PdfReader  # type: ignore
        except ImportError:
            return ""
    try:
        reader = PdfReader(str(path))
    except Exception:
        return ""
    chunks: list[str] = []
    total = 0
    for page in reader.pages:
        try:
            text = page.extract_text() or ""
        except Exception:
            text = ""
        if not text.strip():
            continue
        chunks.append(text)
        total += len(text)
        if total >= max_chars:
            break
    return "\n\n".join(chunks)[:max_chars]


_SIZE_LINE_RE = re.compile(
    r"^(Tiny|Small|Medium|Large|Huge|Gargantuan)\s+"
    r".+,\s*.+$",
    re.IGNORECASE,
)
_AC_RE = re.compile(r"Armor Class\s+(\d+)", re.IGNORECASE)
_HP_RE = re.compile(r"Hit Points\s+(\d+)\b", re.IGNORECASE)
_CR_RE = re.compile(r"Challenge\s+([0-9]+(?:/[0-9]+)?)\s*\(([^)]+)\)?", re.IGNORECASE)
_ATTACK_RE = re.compile(
    r"(?P<name>[A-Z][^.\n]{0,48}?)\.\s*"
    r"(?:Melee or Ranged|Melee|Ranged)\s+(?:Weapon|Spell)\s+Attack:\s*"
    r"(?P<to_hit>[+-]?\d+)\s+to hit[\s\S]*?"
    r"Hit:\s*(?P<hit>[^\n]+(?:\n(?![A-Z][^.\n]{0,40}\.(?:\s|$))[^\n]+)*)",
    re.IGNORECASE,
)
_DAMAGE_DICE_RE = re.compile(
    r"(\d+)\s*\(\s*(\d+d\d+(?:\s*[+-]\s*\d+)?)\s*\)|\b(\d+d\d+(?:\s*[+-]\s*\d+)?)\b|\b(\d+)\s+(?:piercing|slashing|bludgeoning|fire|cold|poison|psychic|necrotic|radiant|thunder|lightning|acid|force)\b",
    re.IGNORECASE,
)
_APPENDIX_START_RE = re.compile(
    r"Appendix\s+\d+\s*:\s*Monster/NPC\s+Statistics|Monster/NPC\s+Statistics",
    re.IGNORECASE,
)
_APPENDIX_END_RE = re.compile(
    r"^(?:Player Handout|Appendix\s+\d+\s*:|Map\s+\d+\s*:)",
    re.IGNORECASE | re.MULTILINE,
)
_MAGIC_ITEM_RE = re.compile(
    r"^(\+?\d*\s*[A-Za-z][A-Za-z' \-]{2,40})\n"
    r"(Magic (?:weapon|item|armor|wand|staff|ring|wondrous item)[^\n]*)\n"
    r"((?:(?!^[A-Z][a-z].{0,40}$).+\n){0,6})",
    re.MULTILINE,
)
_BOILERPLATE_RE = re.compile(
    r"^Not for resale\..*$",
    re.IGNORECASE | re.MULTILINE,
)
def _clean_pdf_lines(text: str) -> list[str]:
    """Drop running headers/footers and collapse blank runs for appendix parsing."""
    lines: list[str] = []
    for raw in (text or "").replace("\u2212", "-").replace("\u2013", "-").splitlines():
        line = raw.strip()
        if not line:
            if lines and lines[-1] != "":
                lines.append("")
            continue
        if re.match(r"^Not for resale\.", line, re.IGNORECASE):
            continue
        if re.match(r"^Permission granted to print", line, re.IGNORECASE):
            continue
        if re.match(r"^DUNGEONS & DRAGONS", line, re.IGNORECASE):
            continue
        if re.match(r"^©\d{4}", line):
            continue
        if re.fullmatch(r"\d{1,3}", line):
            continue
        # Running header with page number: "Adventure Title   26"
        if (
            re.match(r"^.+\s+\d{1,3}$", line)
            and "Armor Class" not in line
            and not _SIZE_LINE_RE.match(line)
        ):
            base = re.sub(r"\s+\d{1,3}$", "", line).strip()
            # Drop short title-like headers; keep lines that look like real content.
            if base and len(base.split()) <= 8 and not base.endswith(","):
                # Still keep if this is immediately before a size line (creature name).
                # Defer that decision — strip page digits only when clearly a header repeat.
                if "of the" in base.lower() or base.lower().endswith("route"):
                    continue
                line = base
        lines.append(line)
    return lines


def _appendix_slice(text: str) -> str:
    """Return Monster/NPC Statistics section when present; else full text."""
    match = _APPENDIX_START_RE.search(text or "")
    if not match:
        return text or ""
    body = text[match.end():]
    end = _APPENDIX_END_RE.search(body)
    if end:
        body = body[: end.start()]
    return body


def _parse_damage_expr(hit: str) -> str:
    hit = (hit or "").strip()
    m = _DAMAGE_DICE_RE.search(hit)
    if not m:
        return hit[:40]
    if m.group(2):
        return re.sub(r"\s+", "", m.group(2))
    if m.group(3):
        return re.sub(r"\s+", "", m.group(3))
    if m.group(1):
        return m.group(1)
    if m.group(4):
        return m.group(4)
    return hit[:40]


def _name_above_size(lines: list[str], size_i: int) -> tuple[str, int]:
    """Return (creature name, index where the name starts) above a size/type line."""
    i = size_i - 1
    while i >= 0 and not lines[i].strip():
        i -= 1
    if i < 0:
        return "", size_i
    second = lines[i].strip()
    if _SIZE_LINE_RE.match(second) or second.lower().startswith("armor class"):
        return "", size_i
    # Two-line name when the line above ends with a comma.
    if i > 0:
        j = i - 1
        while j >= 0 and not lines[j].strip():
            j -= 1
        if j >= 0 and lines[j].strip().endswith(","):
            first = lines[j].strip().rstrip(",").strip()
            role = second.rstrip(",").strip()
            name = re.sub(r"\s+", " ", f"{first}, {role}").strip(" ,")
            return name[:80], j
    name = re.sub(r"\s+", " ", second.rstrip(",")).strip(" ,")
    return name[:80], i


def _split_stat_blocks(appendix: str) -> list[tuple[str, str]]:
    """Return (name, block_text) pairs from a 5e appendix dump."""
    lines = _clean_pdf_lines(appendix)
    size_indexes = [i for i, line in enumerate(lines) if _SIZE_LINE_RE.match(line)]
    blocks: list[tuple[str, str]] = []
    name_starts: list[int] = []
    names: list[str] = []
    for size_i in size_indexes:
        name, name_i = _name_above_size(lines, size_i)
        names.append(name)
        name_starts.append(name_i if name else size_i)
    for bi, size_i in enumerate(size_indexes):
        name = names[bi]
        if not name or len(name) > 80:
            continue
        if name.lower() in {"monster/npc statistics", "statistics", "appendix 1", "actions"}:
            continue
        block_end = name_starts[bi + 1] if bi + 1 < len(name_starts) else len(lines)
        while block_end > size_i and not lines[block_end - 1].strip():
            block_end -= 1
        block = "\n".join(lines[size_i:block_end]).strip()
        if not _AC_RE.search(block) and not _HP_RE.search(block):
            continue
        blocks.append((name, block))
    return blocks


def parse_5e_stat_blocks(text: str) -> list[dict[str, Any]]:
    """Heuristic 5e appendix parser → enemy-shaped dicts (hp/ac/to_hit/damage/attacks)."""
    appendix = _appendix_slice(text)
    out: list[dict[str, Any]] = []
    seen: set[str] = set()
    for name, block in _split_stat_blocks(appendix):
        slug = kits.slug(name) or "enemy"
        if slug in seen:
            n = 2
            while f"{slug}-{n}" in seen:
                n += 1
            slug = f"{slug}-{n}"
        seen.add(slug)
        ac_m = _AC_RE.search(block)
        hp_m = _HP_RE.search(block)
        cr_m = _CR_RE.search(block)
        size_m = _SIZE_LINE_RE.search(block)
        attacks = []
        for am in _ATTACK_RE.finditer(block):
            hit = am.group("hit")
            try:
                to_hit = int(am.group("to_hit"))
            except (TypeError, ValueError):
                to_hit = 0
            attacks.append({
                "name": am.group("name").strip()[:80],
                "to_hit": to_hit,
                "damage": _parse_damage_expr(hit),
                "line": f"{am.group(0).strip()[:240]}",
            })
        primary = attacks[0] if attacks else {}
        tier = "minion"
        if cr_m:
            cr_raw = cr_m.group(1)
            try:
                if "/" in cr_raw:
                    num, den = cr_raw.split("/", 1)
                    cr_val = float(num) / float(den)
                else:
                    cr_val = float(cr_raw)
            except ValueError:
                cr_val = 0.0
            if cr_val >= 3:
                tier = "boss"
            elif cr_val >= 1:
                tier = "elite"
            elif cr_val >= 0.5:
                tier = "standard"
        notes_parts = []
        if size_m:
            notes_parts.append(size_m.group(0).strip())
        if cr_m:
            notes_parts.append(f"CR {cr_m.group(1)}" + (f" ({cr_m.group(2).strip()})" if cr_m.group(2) else ""))
        # Trait lines between Challenge and Actions (short).
        traits = []
        actions_at = re.search(r"^Actions\s*$", block, re.MULTILINE | re.IGNORECASE)
        challenge_at = re.search(r"^Challenge\b", block, re.MULTILINE | re.IGNORECASE)
        if challenge_at and actions_at and actions_at.start() > challenge_at.end():
            mid = block[challenge_at.end(): actions_at.start()]
            for line in mid.splitlines():
                line = line.strip()
                if not line or line.lower().startswith("challenge"):
                    continue
                if re.match(r"^[A-Z][\w' \-]{2,40}\.", line):
                    traits.append(line.split(".", 1)[0][:40])
        if traits:
            notes_parts.append("Traits: " + ", ".join(traits[:6]))
        entry = {
            "id": slug,
            "name": name[:80],
            "hp": int(hp_m.group(1)) if hp_m else 1,
            "max_hp": int(hp_m.group(1)) if hp_m else 1,
            "ac": int(ac_m.group(1)) if ac_m else 10,
            "to_hit": int(primary.get("to_hit") or 0),
            "damage": str(primary.get("damage") or "1d4"),
            "tier": tier,
            "notes": "; ".join(notes_parts)[:500],
            "attack_table": [
                {
                    "band": "",
                    "name": a["name"],
                    "damage": a["damage"],
                    "line": a["line"][:240],
                }
                for a in attacks[:8]
            ],
        }
        # Named unique NPCs often appear as "Name, Role".
        if "," in name and not name.lower().startswith(("the ", "a ")):
            entry["npc"] = True
        out.append(entry)
    return out


def parse_pdf_magic_items(text: str) -> list[dict[str, Any]]:
    """Pull simple magic-item blurbs (name + rarity + effect) from adventure text."""
    cleaned = "\n".join(_clean_pdf_lines(text or ""))
    items: list[dict[str, Any]] = []
    seen: set[str] = set()
    for m in _MAGIC_ITEM_RE.finditer(cleaned):
        name = re.sub(r"\s+", " ", m.group(1)).strip()
        rarity = m.group(2).strip()
        effect = re.sub(r"\s+", " ", m.group(3)).strip()
        if not name or len(name) > 60:
            continue
        # Skip table headers / treasure award rows that aren't items.
        if name.lower() in {"item name", "treasure awards", "permanent magic item distribution"}:
            continue
        if "gp value" in name.lower():
            continue
        slug = kits.slug(name.replace("+", "plus ")) or "item"
        if slug in seen:
            continue
        seen.add(slug)
        items.append({
            "id": slug,
            "name": name[:80],
            "kind": "magic",
            "effect": effect[:500] or rarity,
            "notes": rarity[:200],
            "text": effect[:500] or rarity,
        })
    return items


def parse_pdf_handout_markers(text: str) -> list[dict[str, Any]]:
    """Detect Player Handout / Map appendix markers (often image-only pages)."""
    markers: list[dict[str, Any]] = []
    seen: set[str] = set()
    for m in re.finditer(
        r"^(Player Handout\s+\d+|Map\s+\d+\s*:\s*.+?)\s*$",
        text or "",
        re.MULTILINE | re.IGNORECASE,
    ):
        label = re.sub(r"\s+", " ", m.group(1)).strip()
        slug = kits.slug(label) or "handout"
        if slug in seen:
            continue
        seen.add(slug)
        kind = "maps" if label.lower().startswith("map") else "facts"
        markers.append({"id": slug, "name": label[:80], "kind": kind})
    return markers


def kit_from_pdf_text(text: str) -> dict[str, Any]:
    """Build a kit draft (enemies / npcs / items) from adventure PDF text."""
    enemies: dict[str, Any] = {}
    npcs: dict[str, Any] = {}
    for entry in parse_5e_stat_blocks(text):
        eid = entry["id"]
        enemy = {
            "id": eid,
            "name": entry["name"],
            "hp": entry["hp"],
            "max_hp": entry["max_hp"],
            "ac": entry["ac"],
            "to_hit": entry["to_hit"],
            "damage": entry["damage"],
            "tier": entry["tier"],
            "notes": entry["notes"],
            "attack_table": entry["attack_table"],
        }
        enemies[eid] = enemy
        if entry.get("npc"):
            display = entry["name"].split(",", 1)[0].strip()
            npcs[eid] = {
                "id": eid,
                "name": display or entry["name"],
                "notes": entry["notes"],
                "personality": "",
                "motivations": "",
            }
    items = {row["id"]: row for row in parse_pdf_magic_items(text)}
    return {
        "kinds": [],
        "tables": {
            "enemies": dict(enemies),
            "npcs": dict(npcs),
            "items": dict(items),
        },
        "enemies": enemies,
        "npcs": npcs,
        "items": items,
    }


def _setup_from_pdf_text(text: str, *, title: str = "", limit: int = 900) -> str:
    """Prefer adventure blurb over copyright boilerplate for setup."""
    cleaned = _BOILERPLATE_RE.sub("", text or "")
    lines = []
    for line in cleaned.splitlines():
        s = line.strip()
        if not s:
            if lines and lines[-1] != "":
                lines.append("")
            continue
        if re.match(r"^Not for resale", s, re.IGNORECASE):
            continue
        if re.match(r"^Permission granted", s, re.IGNORECASE):
            continue
        if re.match(r"^©\d{4}", s):
            continue
        if re.match(r"^DUNGEONS & DRAGONS", s, re.IGNORECASE):
            continue
        lines.append(s)
    body = "\n".join(lines).strip()
    if title and body.lower().startswith(title.lower()):
        body = body[len(title):].lstrip(" \n:-")
    # Prefer paragraph after title-like first line.
    paras = [p.strip() for p in re.split(r"\n\s*\n", body) if p.strip()]
    pick = ""
    for para in paras:
        if len(para) < 40:
            continue
        if para.lower().startswith(("credits", "adventure code", "debut:", "release:")):
            continue
        pick = para
        break
    if not pick and paras:
        pick = paras[0]
    return (pick or f"Imported adventure: {title or 'Untitled'}")[:limit]


_PART_RE = re.compile(
    r"^(?:Part|Episode)\s+(\d+)\s*:\s*(.+)$",
    re.IGNORECASE,
)
_AREA_RE = re.compile(r"^(\d+[a-z]?)\.\s+([A-Z][^\n]{1,60})$")
_ENCOUNTER_RE = re.compile(r"^Encounter\s+(\d+)\.\s*(.+)$", re.IGNORECASE)
_SCENE_RE = re.compile(r"^[A-Z][A-Za-z0-9'’\-]*(?:\s+[A-Z][A-Za-z0-9'’\-]*){0,5}$")
_DC_RE = re.compile(
    r"DC\s+(\d+)\s+([A-Za-z]+)(?:\s*\(([A-Za-z /]+)\))?",
    re.IGNORECASE,
)
_FACTION_RE = re.compile(
    r"Faction Assignment\s*\(([^)]+)\)\s*:\s*(.+?)(?=(?:\n\s*Faction Assignment|\n\s*Downtime|\n\s*DM Rewards|\n\s*Appendix|\Z))",
    re.IGNORECASE | re.DOTALL,
)
_TREASURE_AWARD_ROW_RE = re.compile(
    r"^(.+?)\s{2,}(\d+)\s*$",
    re.MULTILINE,
)
_BODY_STOPWORDS = frozenset({
    "introduction", "overview", "adventure background", "adventure hooks",
    "adventure pacing", "pacing the adventure", "developments", "development",
    "treasure", "treasure awards", "xp award", "adjusting the adventure",
    "adjusting the encounter", "roleplaying", "credits", "renown", "downtime",
    "dm rewards", "actions", "reactions", "statistics", "appendix",
    "permanent magic item distribution", "the d&d adventurers", "league",
    "death", "creating characters", "general features", "tactics", "deception",
    "stealth", "assault", "spreading fire", "hostage negotiation",
    "running the assault", "the burning banner", "features", "prerequisites",
    "adventure summary", "sidebar", "using this adventure", "conclusion",
    "rewards", "experience", "combat awards", "noncombat awards",
    "non-combat awards", "magic item rewards", "character rewards",
    "downtime awards", "item name", "gp value",
})
_SCENE_PREFIX_BLOCK = (
    "roleplaying ", "adjusting ", "using ", "running ", "creating ",
    "optional ", "important ", "note ", "tips ", "sidebar ",
)


def _body_text_before_appendix(text: str) -> str:
    match = _APPENDIX_START_RE.search(text or "")
    if match:
        return text[: match.start()]
    # Fallback: cut at first Player Handout / Map appendix page.
    end = re.search(r"^Player Handout\s+\d+", text or "", re.MULTILINE | re.IGNORECASE)
    return text[: end.start()] if end else (text or "")


def _is_area_title(name: str) -> bool:
    name = (name or "").strip().rstrip(".")
    if not name or len(name) > 60:
        return False
    words = name.split()
    if len(words) > 7:
        return False
    low = name.lower()
    if any(tok in low for tok in (" is ", " are ", " can ", " the rowboat", " empty")):
        return False
    if name.endswith(".") and len(words) > 3:
        return False
    return True


def _is_part_title(title: str) -> bool:
    """Reject overview blurbs like 'Riot in Phlan. The adventure begins…'."""
    title = (title or "").strip()
    if not title or len(title) > 48:
        return False
    if ". " in title or title.count(".") > 1:
        return False
    if len(title.split()) > 8:
        return False
    return True


def _is_scene_title(line: str) -> bool:
    s = (line or "").strip()
    if not s or len(s) > 48 or len(s) < 3:
        return False
    if not _SCENE_RE.match(s):
        return False
    low = s.lower()
    if low in _BODY_STOPWORDS:
        return False
    if low.startswith(("part ", "appendix", "chapter ", "table ", "encounter ")):
        return False
    if any(low.startswith(prefix) for prefix in _SCENE_PREFIX_BLOCK):
        return False
    if "gp value" in low or low.startswith("item name"):
        return False
    return True


def _first_readaloud(block: str, *, limit: int = 700) -> str:
    """Prefer italic-ish quoted blocks; else first meaty paragraph."""
    paras = [p.strip() for p in re.split(r"\n\s*\n", block or "") if p.strip()]
    for para in paras:
        # Skip pure GM directive lines.
        if re.match(r"^(Give the players|Players wishing|Adjusting|If the characters)\b", para, re.I):
            continue
        if len(para) < 40:
            continue
        if _PART_RE.match(para.split("\n", 1)[0]) or _AREA_RE.match(para.split("\n", 1)[0]):
            continue
        return re.sub(r"\s+", " ", para)[:limit]
    # Fall back to first non-heading lines.
    lines = []
    for line in (block or "").splitlines():
        s = line.strip()
        if not s:
            if lines:
                break
            continue
        if _PART_RE.match(s) or _AREA_RE.match(s) or _ENCOUNTER_RE.match(s):
            continue
        if _is_scene_title(s):
            continue
        lines.append(s)
        if sum(len(x) for x in lines) > 80:
            break
    return re.sub(r"\s+", " ", " ".join(lines))[:limit]


def harvest_location_features(block: str) -> list[dict[str, Any]]:
    """Pull DC checks and named hazards from an area/scene block."""
    features: list[dict[str, Any]] = []
    seen: set[str] = set()
    for m in _DC_RE.finditer(block or ""):
        dc = m.group(1)
        ability = m.group(2)
        skill = (m.group(3) or "").strip()
        label = f"DC {dc} {ability}" + (f" ({skill})" if skill else "")
        # Surrounding sentence for context.
        start = max(0, m.start() - 80)
        end = min(len(block), m.end() + 120)
        window = re.sub(r"\s+", " ", (block or "")[start:end]).strip()
        fid = kits.slug(f"dc-{dc}-{skill or ability}") or f"dc-{dc}"
        if fid in seen:
            continue
        seen.add(fid)
        features.append({
            "id": fid,
            "name": label[:80],
            "text": window[:400],
        })
        if len(features) >= 8:
            break
    # Named hazard headings that look like short Title Case + hazard words.
    for m in re.finditer(
        r"^((?:Poisonous|Trapped|Hidden|Secret|Collapsed|Burning|Cursed|Locked)\s+[A-Za-z][A-Za-z' \-]{2,40})$",
        block or "",
        re.MULTILINE,
    ):
        name = m.group(1).strip()
        fid = kits.slug(name) or "hazard"
        if fid in seen:
            continue
        seen.add(fid)
        # Take following paragraph.
        after = (block or "")[m.end(): m.end() + 400]
        text = _first_readaloud(after, limit=300) or name
        features.append({"id": fid, "name": name[:80], "text": text})
        if len(features) >= 12:
            break
    return features


def _match_enemies_in_text(blob: str, enemies: dict[str, dict]) -> list[dict[str, Any]]:
    """Match kit enemy names mentioned in an encounter/area blob."""
    if not enemies:
        return []
    low = (blob or "").lower()
    found: list[dict[str, Any]] = []
    # Longest names first so "Winged Kobold" / full titles win.
    ranked = sorted(
        enemies.items(),
        key=lambda kv: len(str(kv[1].get("name") or kv[0])),
        reverse=True,
    )
    used: set[str] = set()
    for eid, enemy in ranked:
        name = str(enemy.get("name") or eid)
        # Prefer the proper name before a comma role.
        primary = name.split(",", 1)[0].strip()
        needles = [n for n in (name, primary) if len(n) >= 3]
        hit = False
        for needle in needles:
            nlow = needle.lower()
            # Word-boundary match; allow simple plurals (orc/orcs, kobold/kobolds).
            pattern = r"\b" + re.escape(nlow) + r"s?\b"
            if re.search(pattern, low):
                hit = True
                break
        if not hit or eid in used:
            continue
        used.add(eid)
        found.append({
            "id": f"{eid}-foe",
            "template_id": eid,
            "name": primary or name,
            "hp": enemy.get("hp", 10),
            "ac": enemy.get("ac", 10),
            "to_hit": enemy.get("to_hit", 0),
            "damage": enemy.get("damage", "1d4"),
        })
        if len(found) >= 6:
            break
    return found


def harvest_treasure_and_objectives(text: str) -> tuple[dict[str, dict], list[dict], list[dict]]:
    """Treasure Awards → items; Faction Assignment → objectives; XP → facts."""
    items: dict[str, dict] = {}
    objectives: list[dict] = []
    facts: list[dict] = []
    body = text or ""

    # Treasure Awards table block.
    awards = re.search(
        r"Treasure Awards\s*(.+?)(?:Permanent Magic Item|Renown|Downtime|Appendix|\Z)",
        body,
        re.IGNORECASE | re.DOTALL,
    )
    if awards:
        block = awards.group(1)
        for line in block.splitlines():
            s = line.strip()
            if not s or s.lower().startswith("item name"):
                continue
            m = re.match(r"^(.+?)\s+(\d+)\s*$", s)
            if not m:
                # Magic item name alone (already handled elsewhere) — skip short headers.
                continue
            name = m.group(1).strip()
            gp = m.group(2)
            if name.lower() in {"item name", "gp value"} or len(name) < 3:
                continue
            if re.match(r"^\+?\d", name):  # +1 Longbow handled as magic item
                continue
            slug = kits.slug(name) or "loot"
            if slug in items:
                continue
            items[slug] = {
                "id": slug,
                "name": name[:80],
                "kind": "loot",
                "notes": f"{gp} gp",
                "effect": f"Worth about {gp} gp.",
                "text": f"Treasure award: {name} ({gp} gp).",
            }

    for m in _FACTION_RE.finditer(body):
        faction = re.sub(r"\s+", " ", m.group(1)).strip()
        detail = re.sub(r"\s+", " ", m.group(2)).strip()
        oid = kits.slug(f"faction-{faction}") or "faction-objective"
        objectives.append({
            "id": oid,
            "name": f"{faction} assignment",
            "text": detail[:500],
        })
        facts.append({
            "id": f"{oid}-note",
            "kind": "gm_secret",
            "text": f"Faction Assignment ({faction}): {detail[:400]}",
        })

    for m in re.finditer(
        r"^XP Award\s*\n(.+?)(?=\n[A-Z][^\n]{0,40}\n|\nTreasure\b|\nEncounter\b|\Z)",
        body,
        re.MULTILINE | re.DOTALL,
    ):
        note = re.sub(r"\s+", " ", m.group(1)).strip()
        if len(note) < 20:
            continue
        fid = kits.slug(f"xp-{note[:40]}") or "xp-award"
        facts.append({
            "id": fid,
            "kind": "gm_secret",
            "text": f"XP Award: {note[:400]}",
        })
    return items, objectives, facts


_CYOA_SECTION_RE = re.compile(r"^#(\d+)\s*$", re.MULTILINE)
_CYOA_GOTO_RE = re.compile(
    r"(?:go\s+to|turn\s+to|see\s+#?)\s*(\d+)\b",
    re.IGNORECASE,
)


def harvest_choose_your_path(
    text: str,
    *,
    enemies: dict[str, dict] | None = None,
    max_sections: int = 80,
) -> dict[str, Any]:
    """Harvest solo 'Choose Your Path' adventures keyed by ``#N`` sections."""
    enemies = enemies or {}
    raw = text or ""
    matches = list(_CYOA_SECTION_RE.finditer(raw))
    if len(matches) < 3:
        return {
            "locations": [],
            "encounters": [],
            "objectives": [],
            "facts": [],
            "items": {},
            "starting_location": "",
            "part_chunks": [],
        }

    sections: list[dict[str, Any]] = []
    for i, match in enumerate(matches[:max_sections]):
        num = match.group(1)
        start = match.end()
        end = matches[i + 1].start() if i + 1 < len(matches) else len(raw)
        # Stop at character sheets / equipment dumps at the back.
        tail = raw[start:end]
        cut = re.search(
            r"\n(?:Pregenerated|Character Sheet|Attribute Modifiers|Experience\nXP Needed)\b",
            tail,
            re.IGNORECASE,
        )
        if cut:
            tail = tail[: cut.start()]
        blob = tail.strip()
        targets = []
        for gm in _CYOA_GOTO_RE.finditer(blob):
            dest = gm.group(1)
            if dest != num and dest not in targets:
                targets.append(dest)
        sid = f"section-{num}"
        name = f"Section {num}"
        # Prefer a short first sentence as a label hint in notes; keep name stable.
        text_body = _first_readaloud(blob, limit=900) or blob[:500]
        features = harvest_location_features(blob)
        foes = []
        combatish = bool(re.search(
            r"\b(attack|combat|fight|battle|weapon|ambushed|charge|roar(?:ing)?|trade blows)\b",
            blob,
            re.I,
        ))
        if combatish:
            foes = _match_enemies_in_text(blob, enemies)[:4]
            # When the PDF has no 5e appendix (e.g. GURPS), stub foes from named creatures.
            if not foes:
                for cm in re.finditer(
                    r"\b((?:ice |blood |tundra |frost |sea )?"
                    r"(?:fiend|troll|wolf|wolves|gargoyle|skeleton|beast|monster|"
                    r"guard|captain|ooze|elemental|demon|wraith))\b",
                    blob,
                    re.I,
                ):
                    label = cm.group(1).strip()
                    if label.lower() in {"monster", "beast", "guard"}:
                        # Prefer more specific names when present.
                        continue
                    eid = kits.slug(label) or "foe"
                    if any(f.get("template_id") == eid for f in foes):
                        continue
                    foes.append({
                        "id": f"{eid}-foe",
                        "template_id": eid,
                        "name": label.title() if label.islower() else label,
                        "hp": 12,
                        "ac": 12,
                        "to_hit": 3,
                        "damage": "1d6",
                    })
                    if len(foes) >= 3:
                        break
            # Prefer specific names (Ice Troll) over generic (Troll).
            trimmed: list[dict[str, Any]] = []
            for foe in sorted(foes, key=lambda f: len(str(f.get("name") or "")), reverse=True):
                name = str(foe.get("name") or "").lower()
                if any(name != str(t.get("name") or "").lower() and name in str(t.get("name") or "").lower() for t in trimmed):
                    continue
                if any(str(t.get("name") or "").lower() in name and name != str(t.get("name") or "").lower() for t in trimmed):
                    # Replace shorter generic already kept.
                    trimmed = [t for t in trimmed if str(t.get("name") or "").lower() not in name]
                trimmed.append(foe)
            foes = trimmed[:3]
        draws = ""
        enc_list = []
        if foes:
            eid = f"enc-{sid}"
            draws = eid
            enc_list.append({
                "id": eid,
                "name": f"Clash at section {num}",
                "location": sid,
                "trigger": f"Conflict in section {num}",
                "enemies": foes,
                "note": f"CYOA section #{num}.",
            })
        sections.append({
            "id": sid,
            "num": int(num),
            "name": name,
            "text": text_body,
            "exits": [f"section-{t}" for t in targets],
            "features": features,
            "draws": draws,
            "kind": "cyoa",
            "encounters": enc_list,
            "targets": targets,
        })

    # Keep only exits that point at harvested sections.
    have = {s["id"] for s in sections}
    for sec in sections:
        sec["exits"] = [e for e in sec["exits"] if e in have]

    encounters = []
    for sec in sections:
        encounters.extend(sec.pop("encounters", []))

    # Objectives: survive / reach castle / escape — from About the Adventure blurb.
    objectives = []
    about = re.search(
        r"About the Adventure\s*(.+?)(?=\n#1\b|\nIf you.?ve never played|\Z)",
        raw,
        re.IGNORECASE | re.DOTALL,
    )
    if about:
        blurb = re.sub(r"\s+", " ", about.group(1)).strip()[:500]
        objectives.append({
            "id": "complete-path",
            "name": "Complete the path",
            "text": blurb or "Survive the Castle of Madness and finish the solo path.",
        })

    facts = []
    # Record branching tip as a GM fact.
    facts.append({
        "id": "cyoa-branching",
        "kind": "gm_secret",
        "text": (
            "Choose-Your-Path solo: places are numbered sections. "
            "Exits follow 'go to N' links from the source text."
        ),
    })

    start = "section-1" if "section-1" in have else (sections[0]["id"] if sections else "")
    # One chunk for optional LLM: opening + about.
    intro = raw[: _CYOA_SECTION_RE.search(raw).start()] if _CYOA_SECTION_RE.search(raw) else raw[:4000]
    part_chunks = [{
        "id": "cyoa-intro",
        "name": "Introduction",
        "text": (intro + "\n\n" + (sections[0]["text"] if sections else ""))[:12000],
    }]

    locations = [
        {
            "id": s["id"],
            "name": s["name"],
            "text": s["text"],
            "exits": s["exits"],
            "features": s["features"],
            "draws": s["draws"],
            "kind": "cyoa",
            "part_id": "",
        }
        for s in sections
    ]
    return {
        "locations": locations,
        "encounters": encounters,
        "objectives": objectives,
        "facts": facts,
        "items": {},
        "starting_location": start,
        "part_chunks": part_chunks,
    }


def harvest_areas_only(
    text: str,
    *,
    enemies: dict[str, dict] | None = None,
    title_hint: str = "",
) -> dict[str, Any]:
    """Site maps with numbered rooms but no Part/Episode hubs (Death House, crypts)."""
    enemies = enemies or {}
    body = _body_text_before_appendix(text)
    lines = _clean_pdf_lines(body)
    marks: list[tuple[int, str, str]] = []  # line_i, key, title
    for i, line in enumerate(lines):
        am = _AREA_RE.match(line)
        if am and _is_area_title(am.group(2)):
            name = am.group(2).strip().rstrip(".")
            if len(name) < 4:
                continue
            marks.append((i, am.group(1), name))
    if len(marks) < 4:
        return {
            "locations": [],
            "encounters": [],
            "objectives": [],
            "facts": [],
            "items": {},
            "starting_location": "",
            "part_chunks": [],
        }

    hub_name = title_hint or _guess_title(text) or "Adventure Site"
    if _looks_like_sentence(hub_name) or hub_name.lower() in _WEAK_TITLES or len(hub_name) < 4:
        hub_name = "Adventure Site"
    hub_id = kits.slug(hub_name) or "adventure-site"
    locations: list[dict[str, Any]] = []
    encounters: list[dict[str, Any]] = []
    area_ids: list[str] = []

    for idx, (line_i, key, title) in enumerate(marks):
        start = line_i + 1
        end = marks[idx + 1][0] if idx + 1 < len(marks) else len(lines)
        blob = "\n".join(lines[start:end]).strip()
        aid = kits.slug(f"area-{key}-{title}") or f"area-{key}"
        foes = _match_enemies_in_text(blob, enemies)[:4]
        combatish = bool(re.search(
            r"\b(combat|fight|attack|ambush|guards?|undead|zombie|skeleton|wolf|wolves)\b",
            blob,
            re.I,
        ))
        draws = ""
        if foes and combatish:
            eid = kits.slug(f"enc-{aid}") or f"enc-{aid}"
            draws = eid
            encounters.append({
                "id": eid,
                "name": title[:80],
                "location": aid,
                "trigger": f"Entering {title}",
                "enemies": foes,
                "note": f"Area {key}.",
            })
        area_ids.append(aid)
        locations.append({
            "id": aid,
            "name": title[:80],
            "text": _first_readaloud(blob) or title,
            "exits": [],
            "features": harvest_location_features(blob),
            "draws": draws,
            "kind": "area",
            "part_id": hub_id,
            "area_key": key,
        })

    # Chain areas and hang them off the hub.
    for i, loc in enumerate(locations):
        exits = [hub_id]
        if i > 0:
            exits.append(locations[i - 1]["id"])
        if i + 1 < len(locations):
            exits.append(locations[i + 1]["id"])
        loc["exits"] = list(dict.fromkeys(exits))

    hub = {
        "id": hub_id,
        "name": hub_name[:80],
        "text": _setup_from_pdf_text(text, title=hub_name, limit=500),
        "exits": list(area_ids[:12]),
        "features": [],
        "draws": "",
        "kind": "part",
        "part_id": hub_id,
    }
    locations.insert(0, hub)
    loot_items, objectives, facts = harvest_treasure_and_objectives(text)
    start = area_ids[0] if area_ids else hub_id
    return {
        "locations": locations,
        "encounters": encounters,
        "objectives": objectives,
        "facts": facts,
        "items": loot_items,
        "starting_location": start,
        "part_chunks": [{
            "id": hub_id,
            "name": hub_name,
            "text": body[:12000],
        }],
    }


def harvest_adventure_body(
    text: str,
    *,
    enemies: dict[str, dict] | None = None,
    title_hint: str = "",
) -> dict[str, Any]:
    """Heuristic Part/area/encounter/objective harvest from adventure body text."""
    enemies = enemies or {}
    # Solo CYOA path books use #N sections instead of Part/area structure.
    if len(_CYOA_SECTION_RE.findall(text or "")) >= 3:
        cyoa = harvest_choose_your_path(text, enemies=enemies)
        if cyoa.get("locations"):
            return cyoa
    body = _body_text_before_appendix(text)
    lines = _clean_pdf_lines(body)

    # Pass 1: parts, areas, encounters — then decide which parts may take free scenes.
    rough: list[tuple[int, str, str, str]] = []
    for i, line in enumerate(lines):
        pm = _PART_RE.match(line)
        if pm:
            title = pm.group(2).strip()
            if _is_part_title(title):
                rough.append((i, "part", pm.group(1), title))
            continue
        am = _AREA_RE.match(line)
        if am and _is_area_title(am.group(2)):
            rough.append((i, "area", am.group(1), am.group(2).strip().rstrip(".")))
            continue
        em = _ENCOUNTER_RE.match(line)
        if em:
            rough.append((i, "encounter", em.group(1), em.group(2).strip()))

    part_keys_with_areas: set[str] = set()
    pending_part_key: str | None = None
    for _i, kind, key, _title in rough:
        if kind == "part":
            pending_part_key = key
        elif kind == "area" and pending_part_key:
            part_keys_with_areas.add(pending_part_key)

    # Pass 2: add scene headings only under parts that have no numbered areas.
    marks: list[tuple[int, str, str, str]] = []
    pending_part_key = None
    rough_i = 0
    for i, line in enumerate(lines):
        while rough_i < len(rough) and rough[rough_i][0] < i:
            rough_i += 1
        if rough_i < len(rough) and rough[rough_i][0] == i:
            kind = rough[rough_i][1]
            if kind == "part":
                pending_part_key = rough[rough_i][2]
            marks.append(rough[rough_i])
            rough_i += 1
            continue
        if (
            pending_part_key
            and pending_part_key not in part_keys_with_areas
            and _is_scene_title(line)
        ):
            marks.append((i, "scene", line, line))

    def block_at(idx: int) -> str:
        start = marks[idx][0] + 1
        end = marks[idx + 1][0] if idx + 1 < len(marks) else len(lines)
        return "\n".join(lines[start:end]).strip()

    parts: list[dict[str, Any]] = []
    areas_by_part: dict[str, list[dict[str, Any]]] = {}
    scenes_by_part: dict[str, list[dict[str, Any]]] = {}
    encounters: list[dict[str, Any]] = []
    current_part_id: str | None = None
    current_place_id: str | None = None
    part_chunks: list[dict[str, str]] = []
    current_part_key: str | None = None

    for idx, (line_i, kind, key, title) in enumerate(marks):
        blob = block_at(idx)
        if kind == "part":
            pid = kits.slug(f"part-{key}-{title}") or f"part-{key}"
            current_part_id = pid
            current_part_key = key
            current_place_id = pid
            loc = {
                "id": pid,
                "name": title[:80],
                "text": _first_readaloud(blob) or f"Part {key}: {title}",
                "exits": [],
                "features": harvest_location_features(blob),
                "draws": "",
                "kind": "part",
                "part_id": pid,
            }
            parts.append(loc)
            areas_by_part.setdefault(pid, [])
            scenes_by_part.setdefault(pid, [])
            # Extend chunk through following non-part marks until next part.
            j = idx + 1
            while j < len(marks) and marks[j][1] != "part":
                j += 1
            chunk_end = marks[j][0] if j < len(marks) else len(lines)
            part_chunks.append({
                "id": pid,
                "name": title,
                "text": "\n".join(lines[line_i:chunk_end])[:12000],
            })
        elif kind == "area" and current_part_id:
            aid = kits.slug(f"area-{key}-{title}") or f"area-{key}"
            # Only wire an encounter when combat language is present near matched foes.
            foes = _match_enemies_in_text(blob, enemies)
            enc_id = ""
            combatish = bool(re.search(
                r"\b(combat|fight|attack|ambush|guards?|bandits?|orcs?|kobolds?|assault)\b",
                blob,
                re.I,
            ))
            if foes and combatish:
                enc_id = kits.slug(f"enc-{aid}") or f"enc-{aid}"
                encounters.append({
                    "id": enc_id,
                    "name": title[:80],
                    "location": aid,
                    "trigger": f"Entering {title}",
                    "enemies": foes[:4],
                    "note": f"Area {key}.",
                })
            loc = {
                "id": aid,
                "name": title[:80],
                "text": _first_readaloud(blob) or title,
                "exits": [],
                "features": harvest_location_features(blob),
                "draws": enc_id,
                "kind": "area",
                "part_id": current_part_id,
                "area_key": key,
            }
            areas_by_part[current_part_id].append(loc)
            current_place_id = aid
        elif kind == "scene" and current_part_id:
            # Skip scenes that duplicate the part title.
            if kits.slug(title) == kits.slug(parts[-1]["name"] if parts else ""):
                continue
            # Parts with a numbered site map are keyed by areas, not free scenes.
            if current_part_key in part_keys_with_areas:
                continue
            # Single-word creature names are appendix bleed, not places.
            if len(title.split()) == 1 and title.lower() in {
                str((enemies or {}).get(eid, {}).get("name") or eid).split(",", 1)[0].lower()
                for eid in (enemies or {})
            }:
                continue
            # Cap scenes per part to keep the graph readable.
            if len(scenes_by_part.get(current_part_id, [])) >= 5:
                continue
            sid = kits.slug(f"scene-{title}") or "scene"
            if any(s["id"] == sid for s in scenes_by_part.get(current_part_id, [])):
                continue
            foes = _match_enemies_in_text(blob, enemies)
            enc_id = ""
            # Only auto-wire scene encounters for clearly combat-titled scenes.
            if foes and re.search(
                r"\b(combat|fight|attack|riot|assault|ambush|looters?|prison break)\b",
                title,
                re.I,
            ):
                enc_id = kits.slug(f"enc-{sid}") or f"enc-{sid}"
                encounters.append({
                    "id": enc_id,
                    "name": title[:80],
                    "location": sid,
                    "trigger": f"Scene: {title}",
                    "enemies": foes[:4],
                    "note": "Scene encounter.",
                })
            loc = {
                "id": sid,
                "name": title[:80],
                "text": _first_readaloud(blob) or title,
                "exits": [],
                "features": harvest_location_features(blob),
                "draws": enc_id,
                "kind": "scene",
                "part_id": current_part_id,
            }
            scenes_by_part[current_part_id].append(loc)
            current_place_id = sid
        elif kind == "encounter":
            place = current_place_id or current_part_id or STUB_START
            foes = _match_enemies_in_text(blob + " " + title, enemies)
            eid = kits.slug(f"encounter-{key}-{title}") or f"encounter-{key}"
            encounters.append({
                "id": eid,
                "name": title[:80],
                "location": place,
                "trigger": f"Encounter {key}: {title}",
                "enemies": (foes or _match_enemies_in_text(title, enemies))[:4],
                "note": f"Encounter {key}.",
            })
            for group in (parts, *(areas_by_part.values()), *(scenes_by_part.values())):
                for loc in group:
                    if loc["id"] == place and not loc.get("draws"):
                        loc["draws"] = eid

    # Build exit graph: parts chain; areas/scenes hang off part + sequential siblings.
    locations: list[dict[str, Any]] = []
    for i, part in enumerate(parts):
        exits = []
        if i > 0:
            exits.append(parts[i - 1]["id"])
        if i + 1 < len(parts):
            exits.append(parts[i + 1]["id"])
        children = list(scenes_by_part.get(part["id"], [])) + list(areas_by_part.get(part["id"], []))
        for child in children:
            exits.append(child["id"])
        part["exits"] = list(dict.fromkeys(exits))
        locations.append(part)
        for ci, child in enumerate(children):
            child_exits = [part["id"]]
            if ci > 0:
                child_exits.append(children[ci - 1]["id"])
            if ci + 1 < len(children):
                child_exits.append(children[ci + 1]["id"])
            child["exits"] = list(dict.fromkeys(child_exits))
            locations.append(child)

    loot_items, objectives, facts = harvest_treasure_and_objectives(text)
    start = parts[0]["id"] if parts else ""
    # Prefer a first scene under part 1 when present (often the actual hook site).
    if parts:
        first_scenes = scenes_by_part.get(parts[0]["id"]) or []
        if first_scenes:
            start = first_scenes[0]["id"]

    # Dedupe encounters by id.
    enc_by_id = {}
    for enc in encounters:
        if not enc.get("enemies"):
            # Keep named encounters even without matched foes — designer can fill.
            enc["enemies"] = enc.get("enemies") or []
        enc_by_id[enc["id"]] = enc

    result = {
        "locations": locations,
        "encounters": list(enc_by_id.values()),
        "objectives": objectives,
        "facts": facts,
        "items": loot_items,
        "starting_location": start,
        "part_chunks": part_chunks,
    }
    # Site maps with numbered rooms but no Part/Episode structure.
    if len(locations) < 4:
        areas_only = harvest_areas_only(text, enemies=enemies, title_hint=title_hint)
        if len(areas_only.get("locations") or []) > len(locations):
            # Keep treasure/objectives already found when areas-only lacks them.
            if not areas_only.get("objectives") and objectives:
                areas_only["objectives"] = objectives
            if not areas_only.get("items") and loot_items:
                areas_only["items"] = loot_items
            if not areas_only.get("facts") and facts:
                areas_only["facts"] = facts
            return areas_only
    return result


def body_harvest_to_ops(harvest: dict[str, Any]) -> list[dict]:
    """Convert harvest_adventure_body output into scenario assist ops."""
    ops: list[dict] = []
    locations = harvest.get("locations") or []
    if not locations:
        return ops
    start = harvest.get("starting_location") or locations[0]["id"]
    # Remove stubs when we have a real graph.
    ops.append({"op": "remove", "collection": "locations", "id": STUB_START})
    ops.append({"op": "remove", "collection": "locations", "id": STUB_HUB})
    ops.append({"op": "set", "path": "starting_location", "value": start})
    for loc in locations:
        ops.append({
            "op": "upsert",
            "collection": "locations",
            "id": loc["id"],
            "value": {
                "id": loc["id"],
                "name": loc.get("name") or loc["id"],
                "text": loc.get("text") or "",
                "exits": list(loc.get("exits") or []),
                "features": list(loc.get("features") or []),
                **({"draws": loc["draws"]} if loc.get("draws") else {}),
            },
        })
    for enc in harvest.get("encounters") or []:
        ops.append({
            "op": "upsert",
            "collection": "encounters",
            "id": enc["id"],
            "value": {
                "id": enc["id"],
                "name": enc.get("name") or enc["id"],
                "trigger": enc.get("trigger") or "",
                "location": enc.get("location") or "",
                "note": enc.get("note") or "",
                "enemies": list(enc.get("enemies") or []),
            },
        })
    for obj in harvest.get("objectives") or []:
        ops.append({
            "op": "upsert",
            "collection": "objectives",
            "id": obj["id"],
            "value": {
                "id": obj["id"],
                "name": obj.get("name") or obj["id"],
                "text": obj.get("text") or "",
            },
        })
    for fact in harvest.get("facts") or []:
        ops.append({
            "op": "upsert",
            "collection": "facts",
            "id": fact["id"],
            "value": {
                "id": fact["id"],
                "kind": fact.get("kind") or "gm_secret",
                "text": fact.get("text") or "",
            },
        })
    return ops


def extract_pdf_page_images(
    path: Path,
    stage: Path,
    *,
    min_width: int = 400,
    min_height: int = 400,
) -> list[dict[str, Any]]:
    """Extract large embedded images from handout/map pages into ``stage/pdf-images``."""
    out: list[dict[str, Any]] = []
    try:
        import fitz  # type: ignore
    except ImportError:
        return out
    try:
        doc = fitz.open(str(path))
    except Exception:
        return out
    dest_root = stage / "pdf-images"
    dest_root.mkdir(parents=True, exist_ok=True)
    try:
        for page_index in range(len(doc)):
            page = doc[page_index]
            page_text = page.get_text("text") or ""
            label_m = re.search(
                r"(Player Handout\s+\d+|Map\s+\d+\s*:\s*.+)",
                page_text,
                re.IGNORECASE,
            )
            label = re.sub(r"\s+", " ", label_m.group(1)).strip() if label_m else ""
            images = page.get_images(full=True)
            if not images:
                continue
            # Prefer the largest image on the page.
            best = None
            best_area = 0
            for img in images:
                xref = img[0]
                try:
                    pix = fitz.Pixmap(doc, xref)
                except Exception:
                    continue
                if pix.n > 4:  # CMYK etc.
                    try:
                        pix = fitz.Pixmap(fitz.csRGB, pix)
                    except Exception:
                        continue
                area = int(pix.width) * int(pix.height)
                if pix.width < min_width or pix.height < min_height:
                    continue
                if area > best_area:
                    best_area = area
                    best = (xref, pix, label)
            if not best:
                continue
            xref, pix, label = best
            slug = kits.slug(label) if label else f"page-{page_index + 1}"
            slug = slug or f"page-{page_index + 1}"
            ext = "png"
            dest = dest_root / f"{slug}.{ext}"
            try:
                pix.save(str(dest))
            except Exception:
                continue
            kind = "maps" if label.lower().startswith("map") else ("facts" if label else "art")
            out.append({
                "path": str(dest),
                "label": label or dest.stem,
                "slug": slug,
                "kind": kind,
                "page": page_index + 1,
            })
    finally:
        doc.close()
    return out


def llm_ops_from_parts(
    part_chunks: list[dict[str, str]],
    *,
    ruleset: str,
    title_hint: str = "",
    provider_name: str = "scripted",
    model: str | None = None,
    decider_model: str | None = None,
    ollama_url: str | None = None,
) -> tuple[list[dict], dict, list[str]]:
    """Refine heuristic places per Part chunk; never required for a playable import."""
    issues: list[str] = []
    if provider_name in ("", "scripted", "offline") or not part_chunks:
        return [], {"kinds": [], "tables": {}}, issues
    merged_ops: list[dict] = []
    merged_kit: dict[str, Any] = {"kinds": [], "tables": {}}
    for chunk in part_chunks[:8]:
        header = (
            f"Refine ONLY places/features for this adventure section. "
            f"Keep location ids stable when possible (prefer id {chunk.get('id')}). "
            f"Do not invent a different adventure.\n\n"
        )
        ops, kit, chunk_issues = llm_ops_from_text(
            header + str(chunk.get("text") or ""),
            ruleset=ruleset,
            title_hint=title_hint,
            provider_name=provider_name,
            model=model,
            decider_model=decider_model,
            ollama_url=ollama_url,
        )
        issues.extend(chunk_issues or [])
        # Keep location/feature/npc/fact upserts and soft set paths; drop stub resets.
        for op in ops:
            if not isinstance(op, dict):
                continue
            if op.get("op") == "set" and op.get("path") in ("ruleset", "starting_location"):
                continue
            if op.get("op") == "upsert" and op.get("collection") == "locations":
                # Don't let LLM reintroduce stub ids.
                if op.get("id") in (STUB_START, STUB_HUB):
                    continue
            merged_ops.append(op)
        merged_kit = _merge_kit_dicts(merged_kit, kit if isinstance(kit, dict) else {})
        if chunk_issues and any("empty content" in str(i) or "fell back" in str(i) for i in chunk_issues):
            issues.append(f"llm chunk {chunk.get('id')} skipped after fallback")
            break
    return merged_ops, merged_kit, issues


def scripted_ops_from_text(
    text: str,
    *,
    ruleset: str,
    title_hint: str = "",
) -> tuple[list[dict], dict]:
    """Deterministic fallback when no LLM is available — still builds a playable stub."""
    title = title_hint or _guess_title(text) or "Imported Pack"
    start = STUB_START
    hub = STUB_HUB
    locations = [
        {
            "op": "upsert",
            "collection": "locations",
            "id": start,
            "value": {
                "id": start,
                "name": "Starting Place",
                "text": "The pack's threshold. Further places wait beyond.",
                "exits": [hub],
                "features": [],
            },
        },
        {
            "op": "upsert",
            "collection": "locations",
            "id": hub,
            "value": {
                "id": hub,
                "name": "Crossroads",
                "text": "A junction drawn from the imported material.",
                "exits": [start],
                "features": [],
            },
        },
    ]
    ops: list[dict] = [
        {"op": "set", "path": "title", "value": title},
        {"op": "set", "path": "ruleset", "value": ruleset},
        {"op": "set", "path": "voice", "value": "Clear table voice, paced for reading aloud."},
        {
            "op": "set",
            "path": "setup",
            "value": (text[:500].strip() or f"Imported adventure: {title}"),
        },
        {"op": "set", "path": "description", "value": f"Imported from a content pack ({title})."},
        {"op": "set", "path": "starting_location", "value": start},
        *locations,
    ]
    # Kit kinds/tables come from the review queue / LLM — not a fixed content set.
    return ops, {"kinds": [], "tables": {}}


_WEAK_TITLES = frozenset({
    "introduction", "contents", "table of contents", "overview", "preface",
    "chapter 1", "chapter i", "adventure", "credits", "copyright",
})


def _looks_like_sentence(line: str) -> bool:
    low = line.lower().strip()
    if low.startswith(("this ", "the following", "welcome to", "note:", "please ", "all ")):
        return True
    if line.endswith(".") or " using " in low or " module " in low:
        return True
    return False


def _guess_title(text: str) -> str:
    # Prefer an explicit adventure name from the About blurb when present.
    about = re.search(
        r"About the Adventure\s+The\s+([A-Z][^.\n]{3,60})\s+is\s+an\s+",
        text or "",
        re.IGNORECASE,
    )
    if about:
        name = about.group(1).strip()
        if name and not _looks_like_sentence(name):
            return name
    quoted = re.search(
        r"[“\"]([A-Z][^”\"]{3,60})[”\"]",
        (text or "")[:4000],
    )
    if quoted:
        name = quoted.group(1).strip()
        if "castle" in name.lower() or "vale" in name.lower() or "adventure" not in name.lower():
            return name
    for line in text.splitlines():
        line = line.strip()
        if 3 < len(line) < 80 and not line.startswith("http"):
            if line.lower() in _WEAK_TITLES or _looks_like_sentence(line):
                continue
            if re.fullmatch(r"\d+", line):
                continue
            return line
    return ""


def _title_from_stem(stem: str) -> str:
    raw = (stem or "").replace("_", " ").replace("-", " ").strip()
    if not raw:
        return ""
    if " " not in raw and raw.islower():
        for glued, spaced in _STEM_PARTICLES:
            if glued in raw:
                raw = raw.replace(glued, spaced)
        raw = " ".join(raw.split())
    return raw.title()


def _settings_narrator() -> str:
    settings = paths.data_dir() / "studio-settings.json"
    if settings.is_file():
        try:
            body = json.loads(settings.read_text(encoding="utf-8"))
            name = str(body.get("narrator") or "").strip()
            if name:
                return name
        except (OSError, TypeError, ValueError, json.JSONDecodeError):
            pass
    return ""


def _default_dicebound_pc() -> dict:
    return {
        "id": "pc",
        "name": "Investigator",
        "kind": "pc",
        "hp": 12,
        "sanity": 13,
        "dice": [
            {"id": "iron", "faces": [{"Brawn": 1}, {"Brawn": 1}, {"Finesse": 1}, {}]},
            {"id": "glass", "faces": [{"Finesse": 1}, {"Vision": 1}, {}, {}]},
            {"id": "bone", "faces": [{"Vision": 1}, {"Insight": 1}, {}, {}]},
            {"id": "ash", "faces": [{"Insight": 1}, {"Brawn": 1}, {}, {}]},
        ],
    }


def llm_ops_from_text(
    text: str,
    *,
    ruleset: str,
    title_hint: str = "",
    provider_name: str = "scripted",
    model: str | None = None,
    decider_model: str | None = None,
    ollama_url: str | None = None,
) -> tuple[list[dict], dict, list[str]]:
    """Ask the configured Studio model for ops JSON; fall back to scripted stub.

    Pack authoring uses the **narrator** (or API model), not the tiny routed
    decider — routed mode still picks the narrator half for this job.
    """
    issues: list[str] = []
    if provider_name in ("", "scripted", "offline") or not text.strip():
        ops, kit = scripted_ops_from_text(text, ruleset=ruleset, title_hint=title_hint)
        return ops, kit, issues
    try:
        from dmcore.provider import OllamaProvider, build_provider
    except Exception as err:  # pragma: no cover
        issues.append(f"provider unavailable: {err}")
        ops, kit = scripted_ops_from_text(text, ruleset=ruleset, title_hint=title_hint)
        return ops, kit, issues

    if ollama_url:
        os.environ.setdefault("DM_OLLAMA_URL", ollama_url.rstrip("/"))

    prompt = (
        "You convert adventure PDF text into Enedi Studio scenario assist ops.\n"
        "Return ONLY one JSON object. No markdown. No commentary.\n"
        "Use names, places, and secrets taken from THIS source text only — "
        "do not invent a fixed sample adventure.\n"
        "Schema:\n"
        "{\n"
        "  \"title\": \"<title from the source>\",\n"
        "  \"ops\": [\n"
        "    {\"op\": \"set\", \"path\": \"title\", \"value\": \"<title from the source>\"},\n"
        "    {\"op\": \"set\", \"path\": \"setup\", \"value\": \"<opening from the source>\"},\n"
        "    {\"op\": \"set\", \"path\": \"voice\", \"value\": \"<tone matching the source>\"},\n"
        "    {\"op\": \"set\", \"path\": \"starting_location\", \"value\": \"<place-id>\"},\n"
        "    {\"op\": \"upsert\", \"collection\": \"locations\", \"id\": \"<place-id>\",\n"
        "     \"value\": {\"id\": \"<place-id>\", \"name\": \"<Place Name>\",\n"
        "               \"text\": \"...\", \"exits\": [\"<other-place-id>\"], \"features\": []}},\n"
        "    {\"op\": \"upsert\", \"collection\": \"npcs\", \"id\": \"<npc-id>\",\n"
        "     \"value\": {\"id\": \"<npc-id>\", \"name\": \"<Npc Name>\", \"text\": \"...\"}},\n"
        "    {\"op\": \"upsert\", \"collection\": \"facts\", \"id\": \"<fact-id>\",\n"
        "     \"value\": {\"id\": \"<fact-id>\", \"kind\": \"gm_secret\", \"text\": \"...\"}}\n"
        "  ],\n"
        "  \"kit\": {\"kinds\": [], \"tables\": {\"items\": {}, \"npcs\": {}, \"enemies\": {}}}\n"
        "}\n"
        f"Ruleset id: {ruleset}.\n"
        "Rules:\n"
        "- Every op MUST use key \"op\" with value set|upsert|patch|remove.\n"
        "- Upserts MUST use \"collection\" + string \"id\" + object \"value\" (never an array).\n"
        "- Locations need text + exits forming a reachable graph from starting_location.\n"
        "- Prefer at least 4 locations, 3 npcs, 2 items, 2 facts, 1 encounter, 1 objective "
        "when the source supports them.\n"
        "- Do NOT set id or party.\n"
        f"Title hint: {title_hint or '(none)'}\n\n"
        f"SOURCE TEXT:\n{text[:24000]}"
    )
    try:
        # Authoring is a long-form JSON job for the narrator / local chat model.
        name = (provider_name or "ollama").lower()
        if name in ("routed", "split", "ollama", "local"):
            narrator = (
                (model or "").strip()
                or os.environ.get("DM_NARRATOR_MODEL", "").strip()
                or os.environ.get("DM_MODEL", "").strip()
                or _settings_narrator()
            )
            if not narrator:
                raise ValueError(
                    "No narrator model configured. Set Account narrator, "
                    "pass model=, or set DM_NARRATOR_MODEL / DM_MODEL."
                )
            provider = OllamaProvider(model=narrator, timeout=600.0)
            issues.append(f"using ollama narrator {narrator}")
        else:
            provider = build_provider(
                name,
                model=model,
                decider_model=decider_model,
                auto_local=False,
            )
            issues.append(f"using provider {getattr(provider, 'name', name)} model={getattr(provider, 'model', model)}")

        reply = provider.chat(
            [{"role": "user", "content": prompt}],
            temperature=0.2,
            format="json",
            think=False,
        )
        body = (getattr(reply, "raw", None) or getattr(reply, "narration", None) or "")
        if not str(body).strip():
            raise ValueError("model returned empty content")
        parsed = _extract_json_object(str(body))
        ops = parsed.get("ops") if isinstance(parsed.get("ops"), list) else []
        kit = parsed.get("kit") if isinstance(parsed.get("kit"), dict) else {}
        title = str(parsed.get("title") or title_hint or "")
        if not ops:
            raise ValueError("model returned no ops")
        ops = normalize_model_ops(ops, title_hint=title or title_hint)
        if title:
            ops = [{"op": "set", "path": "title", "value": title}, *ops]
        # Drop disallowed set-paths early so validation stays clean.
        ops = [
            op for op in ops
            if not (
                isinstance(op, dict)
                and op.get("op") == "set"
                and op.get("path") in ("id", "party")
            )
        ]
        # De-dupe leading title sets.
        seen_title = False
        deduped = []
        for op in ops:
            if op.get("op") == "set" and op.get("path") == "title":
                if seen_title:
                    continue
                seen_title = True
            deduped.append(op)
        return deduped, kit, issues
    except Exception as err:
        issues.append(f"AI parse fell back to stub: {err}")
        ops, kit = scripted_ops_from_text(text, ruleset=ruleset, title_hint=title_hint)
        return ops, kit, issues


def _extract_json_object(text: str) -> dict:
    text = text.strip()
    if text.startswith("```"):
        text = re.sub(r"^```(?:json)?\s*", "", text)
        text = re.sub(r"\s*```$", "", text)
    try:
        value = json.loads(text)
        if isinstance(value, dict):
            return value
    except json.JSONDecodeError:
        pass
    start = text.find("{")
    end = text.rfind("}")
    if start >= 0 and end > start:
        value = json.loads(text[start : end + 1])
        if isinstance(value, dict):
            return value
    raise ValueError("no JSON object in model reply")


def normalize_model_ops(ops: list, *, title_hint: str = "") -> list[dict]:
    """Coerce common LLM shapes into apply_scenario_ops rows."""
    if not isinstance(ops, list):
        return []
    out: list[dict] = []
    location_ids: list[str] = []
    start_id = ""

    def row_id(value: dict, fallback: str) -> str:
        rid = kits.slug(value.get("id") or value.get("name") or fallback) or fallback
        return rid

    def text_of(value: dict) -> str:
        for key in ("text", "description", "summary", "notes", "body"):
            raw = value.get(key)
            if isinstance(raw, str) and raw.strip():
                return raw.strip()
        return ""

    for raw in ops:
        if not isinstance(raw, dict):
            continue
        kind = str(
            raw.get("op")
            or raw.get("apply_scenario_ops")
            or raw.get("action")
            or ""
        ).strip().lower()
        if not kind:
            # Recover typos like {"apply_scenario, ": "upsert", ...}
            for key, value in raw.items():
                key_l = str(key).lower()
                if "apply_scenario" in key_l or key_l in ("operation", "type"):
                    kind = str(value).strip().lower()
                    break
        if not kind:
            continue
        if kind == "set":
            path = str(raw.get("path") or "").strip()
            if path in ("id", "party"):
                continue
            if path and "value" in raw:
                out.append({"op": "set", "path": path, "value": raw.get("value")})
                if path == "starting_location" and isinstance(raw.get("value"), str):
                    start_id = kits.slug(raw.get("value")) or str(raw.get("value"))
            continue
        if kind not in ("upsert", "patch", "remove"):
            continue
        collection = str(
            raw.get("collection")
            or (raw.get("path") if raw.get("path") in (
                "locations", "items", "npcs", "facts", "objectives", "encounters",
            ) else "")
            or ""
        ).strip()
        if not collection:
            continue
        value = raw.get("value")
        # Bulk list upsert: expand into per-row ops.
        if isinstance(value, list):
            for index, item in enumerate(value):
                if not isinstance(item, dict):
                    continue
                rid = row_id(item, f"{collection}-{index + 1}")
                row = dict(item)
                row["id"] = rid
                if collection == "locations":
                    row.setdefault("name", rid.replace("-", " ").title())
                    if "text" not in row:
                        row["text"] = text_of(row) or f"A place called {row['name']}."
                    row.setdefault("exits", [])
                    row.setdefault("features", [])
                    location_ids.append(rid)
                elif collection == "facts":
                    row.setdefault("kind", "gm_secret")
                    if "text" not in row:
                        row["text"] = text_of(row) or row.get("name") or rid
                elif collection == "encounters":
                    row.setdefault("name", rid.replace("-", " ").title())
                    note = text_of(row)
                    if note:
                        row.setdefault("note", note)
                    row.setdefault("trigger", note or f"the party reaches {row['name']}")
                    if not row.get("enemies"):
                        row["enemies"] = [{
                            "id": f"{rid}-foe",
                            "name": f"{row['name']} Foe",
                            "hp": 10,
                            "ac": 12,
                            "to_hit": 1,
                            "damage": "1d6",
                        }]
                elif collection in ("items", "npcs", "objectives"):
                    row.setdefault("name", rid.replace("-", " ").title())
                    if "text" not in row and text_of(row):
                        row["text"] = text_of(row)
                out.append({
                    "op": "upsert",
                    "collection": collection,
                    "id": rid,
                    "value": row,
                })
            continue
        if not isinstance(value, dict):
            value = {}
        rid = str(raw.get("id") or row_id(value, collection)).strip()
        if not rid:
            continue
        row = dict(value)
        row["id"] = rid
        if collection == "locations":
            row.setdefault("name", rid.replace("-", " ").title())
            if "text" not in row:
                row["text"] = text_of(row) or f"A place called {row['name']}."
            row.setdefault("exits", [])
            row.setdefault("features", [])
            location_ids.append(rid)
        elif collection == "facts":
            row.setdefault("kind", "gm_secret")
            if "text" not in row:
                row["text"] = text_of(row) or rid
        elif collection == "encounters":
            row.setdefault("name", rid.replace("-", " ").title())
            note = text_of(row)
            if note:
                row.setdefault("note", note)
            row.setdefault("trigger", note or f"the party reaches {row['name']}")
            if not row.get("enemies"):
                row["enemies"] = [{
                    "id": f"{rid}-foe",
                    "name": f"{row['name']} Foe",
                    "hp": 10,
                    "ac": 12,
                    "to_hit": 1,
                    "damage": "1d6",
                }]
        out.append({"op": kind, "collection": collection, "id": rid, "value": row}
                   if kind != "remove" else {"op": "remove", "collection": collection, "id": rid})

    # Ensure a reachable location graph when the model omitted exits.
    if location_ids:
        start = start_id or location_ids[0]
        if start not in location_ids:
            location_ids.insert(0, start)
            out.insert(0, {
                "op": "upsert",
                "collection": "locations",
                "id": start,
                "value": {
                    "id": start,
                    "name": start.replace("-", " ").title(),
                    "text": "The adventure begins here.",
                    "exits": [location_ids[1]] if len(location_ids) > 1 else [],
                    "features": [],
                },
            })
        # Patch exits into a simple chain + return edges.
        by_id = {}
        for op in out:
            if op.get("op") == "upsert" and op.get("collection") == "locations":
                by_id[op["id"]] = op["value"]
        ordered = [start] + [lid for lid in location_ids if lid != start]
        for index, lid in enumerate(ordered):
            row = by_id.get(lid)
            if not row:
                continue
            exits = [e for e in (row.get("exits") or []) if isinstance(e, str)]
            if index + 1 < len(ordered):
                exits.append(ordered[index + 1])
            if index > 0:
                exits.append(ordered[index - 1])
            # unique preserve order
            row["exits"] = list(dict.fromkeys(exits))
        # Force starting_location set.
        out = [op for op in out if not (op.get("op") == "set" and op.get("path") == "starting_location")]
        out.insert(0, {"op": "set", "path": "starting_location", "value": start})
        if title_hint:
            out.insert(0, {"op": "set", "path": "title", "value": title_hint})

    # De-dupe identical set title ops while keeping last non-empty.
    return out


def heuristic_ops_from_queue(
    queue: dict[str, Any],
    *,
    title_hint: str = "",
    setup_hint: str = "",
) -> tuple[list[dict], dict]:
    """Build a playable scenario scaffold from review-row heuristics alone."""
    ruleset = str(queue.get("ruleset") or DEFAULT_RULESET)
    title = title_hint or str(queue.get("title") or "") or "Imported Pack"
    ops, kit = scripted_ops_from_text(
        setup_hint,
        ruleset=ruleset,
        title_hint=title,
    )
    # Replace stub graph with selected map places when present.
    location_rows = [
        row for row in queue.get("rows") or []
        if row.get("selected") and row.get("action") == "location"
    ]
    if location_rows:
        ops = [
            op for op in ops
            if not (
                isinstance(op, dict)
                and op.get("op") == "upsert"
                and op.get("collection") == "locations"
            )
        ]
        ids = [str(row.get("slug") or f"place-{i}") for i, row in enumerate(location_rows)]
        start = ids[0]
        ops = [
            op for op in ops
            if not (isinstance(op, dict) and op.get("op") == "set" and op.get("path") == "starting_location")
        ]
        # Drop scaffold places left by create_scenario_file / scripted stub.
        for stub_id in (STUB_START, STUB_HUB):
            ops.append({"op": "remove", "collection": "locations", "id": stub_id})
        ops.append({"op": "set", "path": "starting_location", "value": start})
        for index, row in enumerate(location_rows):
            lid = ids[index]
            exits = []
            if index > 0:
                exits.append(ids[index - 1])
            if index + 1 < len(ids):
                exits.append(ids[index + 1])
            ops.append({
                "op": "upsert",
                "collection": "locations",
                "id": lid,
                "value": {
                    "id": lid,
                    "name": row.get("label") or lid,
                    "text": f"Mapped place from {row.get('source')}.",
                    "exits": exits,
                    "features": [],
                },
            })
    else:
        ops = _append_map_location_ops(ops, queue)

    # Handouts / letters → facts
    for row in queue.get("rows") or []:
        if not row.get("selected") or row.get("action") != "fact":
            continue
        fid = str(row.get("slug") or "fact")
        ops.append({
            "op": "upsert",
            "collection": "facts",
            "id": fid,
            "value": {
                "id": fid,
                "kind": "gm_secret",
                "text": f"Handout from {row.get('source')}: {row.get('label')}.",
            },
        })

    # Puzzles → kit template + fact hook + objective
    for row in queue.get("rows") or []:
        if not row.get("selected") or row.get("action") != "puzzle":
            continue
        pid = str(row.get("slug") or "puzzle")
        ops.append({
            "op": "upsert",
            "collection": "facts",
            "id": f"{pid}-hook",
            "value": {
                "id": f"{pid}-hook",
                "kind": "gm_secret",
                "text": f"Puzzle material from {row.get('source')} ({row.get('label')}).",
            },
        })
        ops.append({
            "op": "upsert",
            "collection": "objectives",
            "id": f"solve-{pid}",
            "value": {
                "id": f"solve-{pid}",
                "name": f"Solve {row.get('label') or pid}",
                "text": f"Work the puzzle from {row.get('source')}.",
            },
        })
        # Treat as a kit puzzles row for library seeding.
        kit_rows = queue.setdefault("_puzzle_kit_rows", [])
        kit_rows.append({
            **row,
            "action": "kit",
            "kind": "puzzles",
            "selected": True,
        })

    # Portrait / NPC-looking assets → lightweight NPC stubs
    for row in queue.get("rows") or []:
        if not row.get("selected"):
            continue
        if row.get("action") == "kit" and row.get("kind") == "npcs":
            nid = str(row.get("slug") or "npc")
            ops.append({
                "op": "upsert",
                "collection": "npcs",
                "id": nid,
                "value": {
                    "id": nid,
                    "name": row.get("label") or nid,
                    "text": f"Imported from {row.get('source')}.",
                },
            })
        elif row.get("action") == "asset" and row.get("kind") == "portraits":
            nid = str(row.get("slug") or "npc")
            ops.append({
                "op": "upsert",
                "collection": "npcs",
                "id": nid,
                "value": {
                    "id": nid,
                    "name": row.get("label") or nid,
                    "text": f"Portrait from {row.get('source')}.",
                    "portrait": "",  # filled on commit once copied
                },
            })

    # Fold temporary puzzle→kit seeds into the queue view used by kit merge.
    if queue.get("_puzzle_kit_rows"):
        seeded = dict(queue)
        seeded["rows"] = list(queue.get("rows") or []) + list(queue.get("_puzzle_kit_rows") or [])
        kit = _merge_kit_from_queue(kit, seeded)
        queue.pop("_puzzle_kit_rows", None)
    else:
        kit = _merge_kit_from_queue(kit, queue)
    return ops, kit


def enrich_queue_with_pdfs(
    queue: dict[str, Any],
    stage: Path,
    *,
    provider_name: str = "scripted",
    model: str | None = None,
    decider_model: str | None = None,
    ollama_url: str | None = None,
) -> dict[str, Any]:
    """Heuristic scaffold first; optional LLM layers prose/graph on that data."""
    ruleset = str(queue.get("ruleset") or DEFAULT_RULESET)
    pdf_texts: list[str] = []
    title_hint = str(queue.get("title") or "")
    for row in queue.get("rows") or []:
        if row.get("action") != "pdf":
            continue
        path = _ensure_local_file(row, stage)
        if path is None:
            row["status"] = "needs_fix"
            row["issues"] = ["PDF could not be staged."]
            continue
        text = extract_pdf_text(path)
        if not text.strip():
            row["status"] = "needs_fix"
            row["issues"] = ["No extractable text (scanned PDF?)."]
            row["selected"] = False
            continue
        pdf_texts.append(text)
        from_file = _title_from_stem(path.stem)
        guessed = _guess_title(text)
        if guessed and not _looks_like_sentence(guessed) and len(guessed) <= 48:
            pick = guessed
        else:
            pick = from_file or guessed or row.get("label") or path.stem
        title_hint = title_hint or pick
        # Prefer a filename stem when the PDF head yields a weak title.
        weak_title = (
            not title_hint
            or _looks_like_sentence(title_hint)
            or title_hint.lower() in _WEAK_TITLES
            or title_hint.lower() in {
                "written by", "navigator", "endings", "credits",
                "design and cartography by", "additional play", "winter’s", "winter's",
            }
            or len(title_hint) < 4
            or title_hint.rstrip().endswith((",", " the", " The", " of", " Of"))
            or re.match(r"^(For |The [a-z]|In |When |As )", title_hint or "")
        )
        if weak_title:
            stem_title = _title_from_stem(path.stem)
            # Strip adventure-code / product prefixes.
            stem_title = re.sub(
                r"^(DDEX\d+[A-Za-z0-9\-]*\s*|DDAL\d+\s*|DRA\d+\s*|"
                r"Hoarddragonqueen\s*|Curse Of Strahd\s*|dnd5|Iceroadadv\d+\s*)",
                "",
                stem_title,
                flags=re.I,
            ).strip(" _-")
            stem_title = re.sub(r"[_ ]+", " ", stem_title).strip()
            if stem_title and len(stem_title) > 3:
                title_hint = stem_title.title() if stem_title.islower() else stem_title
        row["payload"] = {"chars": len(text), "path": str(path)}
        row["status"] = "parsed"

    if not title_hint:
        # Single-file / folder name fallbacks from rows.
        for row in queue.get("rows") or []:
            if row.get("selected") and row.get("label"):
                title_hint = str(row.get("label"))
                break
        title_hint = title_hint or "Imported Pack"

    joined_pdf = "\n\n".join(pdf_texts)
    setup_hint = _setup_from_pdf_text(joined_pdf, title=title_hint) if pdf_texts else ""
    ops, kit = heuristic_ops_from_queue(
        queue,
        title_hint=title_hint,
        setup_hint=setup_hint,
    )
    queue["ai_issues"] = ["heuristic scaffold"]
    part_chunks: list[dict[str, str]] = []

    # Deterministic PDF harvest: appendix kit + adventure body + page images.
    if pdf_texts:
        appendix_kit = kit_from_pdf_text(joined_pdf)
        kit = _merge_kit_dicts(kit, appendix_kit)
        enemy_count = len((appendix_kit.get("enemies") or {}))
        item_count = len((appendix_kit.get("items") or {}))
        npc_count = len((appendix_kit.get("npcs") or {}))
        harvest = harvest_adventure_body(
            joined_pdf,
            enemies=appendix_kit.get("enemies") or {},
            title_hint=title_hint,
        )
        part_chunks = list(harvest.get("part_chunks") or [])
        body_ops = body_harvest_to_ops(harvest)
        if body_ops:
            # Drop stub location upserts before merging the real graph.
            ops = [
                op for op in ops
                if not (
                    isinstance(op, dict)
                    and op.get("op") == "upsert"
                    and op.get("collection") == "locations"
                    and op.get("id") in (STUB_START, STUB_HUB)
                )
            ]
            ops = _merge_ops(ops, body_ops)
        # Treasure award items fold into kit.
        loot = harvest.get("items") or {}
        if loot:
            loot_kit = {
                "kinds": [],
                "tables": {"items": dict(loot)},
                "items": dict(loot),
            }
            kit = _merge_kit_dicts(kit, loot_kit)
            item_count += len(loot)
        # Promote encounter stub foes into kit.enemies when missing (CYOA / GURPS).
        stub_enemies: dict[str, dict] = {}
        for enc in harvest.get("encounters") or []:
            for foe in enc.get("enemies") or []:
                tid = str(foe.get("template_id") or "").strip()
                if not tid or tid in (kit.get("enemies") or {}) or tid in stub_enemies:
                    continue
                stub_enemies[tid] = {
                    "id": tid,
                    "name": foe.get("name") or tid,
                    "hp": foe.get("hp", 12),
                    "max_hp": foe.get("hp", 12),
                    "ac": foe.get("ac", 12),
                    "to_hit": foe.get("to_hit", 3),
                    "damage": foe.get("damage", "1d6"),
                    "tier": "minion",
                    "notes": "Stubbed from adventure text (no full stat block).",
                    "attack_table": [],
                }
        if stub_enemies:
            kit = _merge_kit_dicts(kit, {
                "kinds": [],
                "tables": {"enemies": dict(stub_enemies)},
                "enemies": dict(stub_enemies),
            })
            enemy_count += len(stub_enemies)

        place_count = len(harvest.get("locations") or [])
        enc_count = len(harvest.get("encounters") or [])
        obj_count = len(harvest.get("objectives") or [])
        queue["ai_issues"] = [
            "heuristic scaffold",
            (
                f"appendix harvest: {enemy_count} enemies, {npc_count} npcs, "
                f"{len(appendix_kit.get('items') or {})} magic items"
            ),
            (
                f"body harvest: {place_count} places, {enc_count} encounters, "
                f"{obj_count} objectives, {len(loot)} loot rows"
            ),
        ]

        existing_slugs = {
            str(row.get("slug"))
            for row in (queue.get("rows") or [])
            if row.get("slug")
        }

        def _add_row(**kwargs: Any) -> None:
            slug = str(kwargs.get("slug") or "")
            if slug and slug in existing_slugs:
                return
            queue.setdefault("rows", []).append(kwargs)
            if slug:
                existing_slugs.add(slug)

        for eid, enemy in (appendix_kit.get("enemies") or {}).items():
            _add_row(
                id=f"appendix-enemy-{eid}",
                drive_id="",
                source="pdf-appendix",
                label=enemy.get("name") or eid,
                slug=eid,
                action="kit",
                kind="enemies",
                selected=True,
                status="parsed",
                issues=[],
                payload={
                    "hp": enemy.get("hp"),
                    "ac": enemy.get("ac"),
                    "to_hit": enemy.get("to_hit"),
                    "damage": enemy.get("damage"),
                    "max_hp": enemy.get("max_hp"),
                    "tier": enemy.get("tier"),
                    "attack_table": enemy.get("attack_table") or [],
                    "attacks": len(enemy.get("attack_table") or []),
                },
                local="",
            )
        for iid, item in {**(appendix_kit.get("items") or {}), **loot}.items():
            _add_row(
                id=f"appendix-item-{iid}",
                drive_id="",
                source="pdf-appendix",
                label=item.get("name") or iid,
                slug=iid,
                action="kit",
                kind="items",
                selected=True,
                status="parsed",
                issues=[],
                payload={"notes": item.get("notes"), "effect": item.get("effect")},
                local="",
            )
        for loc in harvest.get("locations") or []:
            _add_row(
                id=f"body-place-{loc['id']}",
                drive_id="",
                source="pdf-body",
                label=loc.get("name") or loc["id"],
                slug=loc["id"],
                action="location",
                kind="locations",
                selected=True,
                status="parsed",
                issues=[],
                payload={
                    "features": len(loc.get("features") or []),
                    "draws": loc.get("draws") or "",
                    "part_id": loc.get("part_id") or "",
                },
                local="",
            )
        for enc in harvest.get("encounters") or []:
            _add_row(
                id=f"body-enc-{enc['id']}",
                drive_id="",
                source="pdf-body",
                label=enc.get("name") or enc["id"],
                slug=enc["id"],
                action="kit",
                kind="enemies",
                selected=True,
                status="parsed",
                issues=[],
                payload={
                    "encounter": True,
                    "location": enc.get("location"),
                    "enemies": [e.get("template_id") or e.get("name") for e in (enc.get("enemies") or [])],
                },
                local="",
            )

        # Embedded handout/map images from each source PDF.
        pdf_paths = []
        for row in queue.get("rows") or []:
            if row.get("action") != "pdf":
                continue
            payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
            p = payload.get("path") or row.get("local")
            if p and Path(p).is_file():
                pdf_paths.append(Path(p))
        image_rows = 0
        for pdf_path in pdf_paths:
            for image in extract_pdf_page_images(pdf_path, stage):
                slug = image["slug"]
                is_map = image.get("kind") == "maps"
                is_handout = image.get("kind") == "facts"
                # Replace marker-only rows with real image locals.
                replaced = False
                for row in queue.get("rows") or []:
                    if row.get("slug") == slug:
                        row["local"] = image["path"]
                        row["source"] = image["path"]
                        row["status"] = "parsed"
                        row["issues"] = []
                        row["action"] = "location" if is_map else ("fact" if is_handout else "asset")
                        row["kind"] = "locations" if is_map else ("facts" if is_handout else "art")
                        row["selected"] = True
                        replaced = True
                        break
                if not replaced:
                    _add_row(
                        id=f"pdf-image-{slug}",
                        drive_id="",
                        source=image["path"],
                        label=image.get("label") or slug,
                        slug=slug,
                        action="location" if is_map else ("fact" if is_handout else "asset"),
                        kind="locations" if is_map else ("facts" if is_handout else "art"),
                        selected=True,
                        status="parsed",
                        issues=[],
                        payload={"page": image.get("page")},
                        local=image["path"],
                    )
                image_rows += 1
                if is_handout:
                    ops.append({
                        "op": "upsert",
                        "collection": "facts",
                        "id": slug,
                        "value": {
                            "id": slug,
                            "kind": "handout",
                            "text": f"Player handout: {image.get('label')}.",
                        },
                    })
        if image_rows:
            queue["ai_issues"] = list(queue.get("ai_issues") or []) + [
                f"pdf images: {image_rows} extracted"
            ]
            ops = _append_map_location_ops(ops, queue)

        # Marker fallbacks when image extract unavailable.
        for marker in parse_pdf_handout_markers(joined_pdf):
            mid = marker["id"]
            if mid in existing_slugs:
                continue
            is_map = marker.get("kind") == "maps"
            _add_row(
                id=f"appendix-marker-{mid}",
                drive_id="",
                source="pdf-appendix",
                label=marker.get("name") or mid,
                slug=mid,
                action="location" if is_map else "fact",
                kind="locations" if is_map else "facts",
                selected=True,
                status="parsed",
                issues=["Image-only page — bind art manually if needed."],
                payload={},
                local="",
            )
            if not is_map:
                ops.append({
                    "op": "upsert",
                    "collection": "facts",
                    "id": mid,
                    "value": {
                        "id": mid,
                        "kind": "handout",
                        "text": f"Player handout marker: {marker.get('name')}.",
                    },
                })
            elif not any(
                isinstance(op, dict)
                and op.get("op") == "upsert"
                and op.get("collection") == "locations"
                and op.get("id") == mid
                for op in ops
            ):
                ops = _append_map_location_ops(ops, queue)

        if setup_hint:
            ops = [
                op for op in ops
                if not (
                    isinstance(op, dict)
                    and op.get("op") == "set"
                    and op.get("path") == "setup"
                )
            ]
            ops.insert(0, {"op": "set", "path": "setup", "value": setup_hint})
        for nid, npc in (appendix_kit.get("npcs") or {}).items():
            ops.append({
                "op": "upsert",
                "collection": "npcs",
                "id": nid,
                "value": {
                    "id": nid,
                    "name": npc.get("name") or nid,
                    "text": npc.get("notes") or f"Imported from appendix ({nid}).",
                },
            })

    # Optional LLM refine: prefer per-Part chunks once body harvest exists.
    use_llm = provider_name not in ("", "scripted", "offline") and bool(pdf_texts)
    if use_llm:
        if part_chunks:
            llm_ops, llm_kit, issues = llm_ops_from_parts(
                part_chunks,
                ruleset=ruleset,
                title_hint=title_hint,
                provider_name=provider_name,
                model=model,
                decider_model=decider_model,
                ollama_url=ollama_url,
            )
            queue["ai_issues"] = (queue.get("ai_issues") or []) + (
                issues or ["llm layered per part chunk"]
            )
        else:
            llm_ops, llm_kit, issues = llm_ops_from_text(
                joined_pdf,
                ruleset=ruleset,
                title_hint=title_hint,
                provider_name=provider_name,
                model=model,
                decider_model=decider_model,
                ollama_url=ollama_url,
            )
            queue["ai_issues"] = (queue.get("ai_issues") or []) + (
                issues or ["llm layered on heuristic scaffold"]
            )
        ops = _merge_ops(ops, llm_ops)
        kit = _merge_kit_dicts(kit, llm_kit)
        kit = _merge_kit_from_queue(kit, queue)

    queue["ops"] = ops
    queue["kit"] = kit
    queue["title"] = title_hint
    queue["scenario_id"] = kits.slug(title_hint) or "imported-pack"

    checked = author.apply_scenario_ops(
        ops,
        document=_minimal_document(ruleset, queue["scenario_id"], queue["title"]),
        commit=False,
    )
    queue["validation_ok"] = bool(checked.get("ok"))
    queue["validation_issues"] = checked.get("issues") or []
    if not checked.get("ok"):
        for row in queue["rows"]:
            if row.get("action") in ("pdf", "location"):
                row["status"] = "needs_fix"
                row["issues"] = list(checked.get("issues") or [])[:8]
    return queue


def _merge_ops(base: list[dict], overlay: list[dict]) -> list[dict]:
    """Overlay LLM ops onto the heuristic scaffold (LLM wins on same path/id)."""
    out = list(base)
    set_paths = {
        i for i, op in enumerate(out)
        if isinstance(op, dict) and op.get("op") == "set"
    }
    upsert_keys = {
        (op.get("collection"), op.get("id")): i
        for i, op in enumerate(out)
        if isinstance(op, dict) and op.get("op") == "upsert"
    }
    for op in overlay:
        if not isinstance(op, dict):
            continue
        if op.get("op") == "set":
            path = op.get("path")
            replaced = False
            for i in list(set_paths):
                if out[i].get("path") == path:
                    out[i] = op
                    replaced = True
                    break
            if not replaced:
                out.append(op)
            continue
        if op.get("op") == "upsert":
            key = (op.get("collection"), op.get("id"))
            if key in upsert_keys:
                # Prefer LLM prose but keep heuristic art/exits when LLM omitted them.
                prior = out[upsert_keys[key]].get("value") or {}
                value = dict(op.get("value") or {})
                if not value.get("exits") and prior.get("exits"):
                    value["exits"] = list(prior.get("exits") or [])
                if not value.get("art") and prior.get("art"):
                    value["art"] = prior.get("art")
                if not value.get("text") and prior.get("text"):
                    value["text"] = prior.get("text")
                op = {**op, "value": value}
                out[upsert_keys[key]] = op
            else:
                out.append(op)
                upsert_keys[key] = len(out) - 1
            continue
        out.append(op)
    return out


def _merge_kit_dicts(base: dict | None, overlay: dict | None) -> dict:
    merged = {
        "kinds": list((base or {}).get("kinds") or []),
        "tables": dict((base or {}).get("tables") or {}),
    }
    for key in kits.BUILTIN_KINDS:
        if isinstance((base or {}).get(key), dict):
            merged[key] = dict((base or {}).get(key) or {})
    overlay = overlay or {}
    by_id = {row.get("id"): row for row in merged["kinds"] if isinstance(row, dict)}
    for row in overlay.get("kinds") or []:
        if isinstance(row, dict) and row.get("id"):
            by_id[row["id"]] = row
    merged["kinds"] = list(by_id.values())
    for kind, table in (overlay.get("tables") or {}).items():
        if isinstance(table, dict):
            bucket = merged["tables"].setdefault(kind, {})
            if isinstance(bucket, dict):
                bucket.update(table)
    for key in kits.BUILTIN_KINDS:
        if isinstance(overlay.get(key), dict):
            merged[key] = {**(merged.get(key) or {}), **overlay[key]}
    return merged


def _starting_location_from_ops(ops: list[dict]) -> str:
    for op in ops:
        if (
            isinstance(op, dict)
            and op.get("op") == "set"
            and op.get("path") == "starting_location"
            and isinstance(op.get("value"), str)
            and op.get("value").strip()
        ):
            return kits.slug(op["value"]) or str(op["value"]).strip()
    for op in ops:
        if (
            isinstance(op, dict)
            and op.get("op") == "upsert"
            and op.get("collection") == "locations"
            and isinstance(op.get("id"), str)
            and op.get("id").strip()
        ):
            return op["id"]
    return STUB_START


def _append_map_location_ops(ops: list[dict], queue: dict) -> list[dict]:
    """Attach selected map image rows as reachable places off the authored hub."""
    ops = list(ops)
    hub = _starting_location_from_ops(ops)
    by_id: dict[str, dict] = {}
    for op in ops:
        if (
            isinstance(op, dict)
            and op.get("op") == "upsert"
            and op.get("collection") == "locations"
            and isinstance(op.get("id"), str)
            and isinstance(op.get("value"), dict)
        ):
            by_id[op["id"]] = op["value"]
    # Prefer an existing non-start hub with the most exits; else the start place.
    if hub in by_id and len(by_id) > 1:
        # Keep maps hanging off the start so reachability stays simple.
        pass
    map_ids: list[str] = []
    for row in queue.get("rows") or []:
        if row.get("action") != "location" or not row.get("selected"):
            continue
        lid = str(row.get("slug") or "place")
        if lid in by_id or lid in (STUB_START, STUB_HUB, hub):
            continue
        map_ids.append(lid)
        ops.append({
            "op": "upsert",
            "collection": "locations",
            "id": lid,
            "value": {
                "id": lid,
                "name": row.get("label") or lid,
                "text": f"Mapped place from {row.get('source')}.",
                "exits": [hub],
                "features": [],
            },
        })
        by_id[lid] = ops[-1]["value"]
    if map_ids:
        hub_row = by_id.get(hub)
        if hub_row is None:
            hub_row = {
                "id": hub,
                "name": hub.replace("-", " ").title() or "Start",
                "text": "A hub linking the imported maps.",
                "exits": list(map_ids),
                "features": [],
            }
            ops.append({
                "op": "upsert",
                "collection": "locations",
                "id": hub,
                "value": hub_row,
            })
            by_id[hub] = hub_row
        else:
            exits = [e for e in (hub_row.get("exits") or []) if isinstance(e, str)]
            exits.extend(map_ids)
            hub_row["exits"] = list(dict.fromkeys(exits))
        # Ensure starting_location is set when we only had maps.
        if not any(
            isinstance(op, dict)
            and op.get("op") == "set"
            and op.get("path") == "starting_location"
            for op in ops
        ):
            ops.insert(0, {"op": "set", "path": "starting_location", "value": hub})
    return ops


def _merge_kit_from_queue(kit: dict | None, queue: dict) -> dict:
    """Seed kit kinds/tables from selected kit rows (species, spells, items, …)."""
    merged: dict[str, Any] = {
        "kinds": list((kit or {}).get("kinds") or []),
        "tables": dict((kit or {}).get("tables") or {}),
    }
    for key in kits.BUILTIN_KINDS:
        if isinstance((kit or {}).get(key), dict):
            merged[key] = dict((kit or {}).get(key) or {})
    have = {row.get("id") for row in merged["kinds"] if isinstance(row, dict)}
    for row in queue.get("rows") or []:
        if not row.get("selected") or row.get("action") != "kit":
            continue
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        if payload.get("encounter"):
            # Encounter review rows are not kit enemy templates.
            continue
        kind = str(row.get("kind") or "items")
        slug = str(row.get("slug") or "entry")
        if kind not in have and kind not in kits.BUILTIN_KINDS:
            merged["kinds"].append({
                "id": kind,
                "label": kind.replace("-", " ").title(),
                "editor": "generic",
                "fields": ["summary", "notes", "art"],
            })
            have.add(kind)
        bucket = merged["tables"].setdefault(kind, {})
        if not isinstance(bucket, dict):
            bucket = {}
            merged["tables"][kind] = bucket
        # Prefer already-harvested appendix/LLM rows (hp/ac/attacks) over thin stubs.
        existing = bucket.get(slug) if isinstance(bucket.get(slug), dict) else None
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        if existing and (
            existing.get("hp") is not None
            or existing.get("ac") is not None
            or existing.get("attack_table")
            or existing.get("effect")
        ):
            existing.setdefault("id", slug)
            existing.setdefault("name", row.get("label") or slug)
            continue
        entry = {
            "id": slug,
            "name": row.get("label") or slug,
            "summary": f"Imported from {row.get('source')}",
            "notes": f"Imported from {row.get('source')}",
        }
        if kind == "enemies":
            for key in ("hp", "ac", "to_hit", "damage", "max_hp", "tier"):
                if payload.get(key) is not None:
                    entry[key] = payload[key]
            if payload.get("attack_table"):
                entry["attack_table"] = payload["attack_table"]
        if kind == "items":
            for key in ("effect", "notes", "kind", "text"):
                if payload.get(key):
                    entry[key] = payload[key]
        # Also keep top-level builtins in sync when present.
        if kind in kits.BUILTIN_KINDS:
            top = merged.setdefault(kind, {})
            if isinstance(top, dict) and slug not in top:
                top[slug] = dict(entry)
        bucket[slug] = entry
    return merged


def _ensure_local_file(row: dict, stage: Path) -> Path | None:
    local = row.get("local")
    if local and Path(local).is_file():
        return Path(local)
    rel = str(row.get("source") or row.get("name") or "")
    dest = stage / rel
    if dest.is_file():
        return dest
    drive_id = row.get("drive_id")
    if drive_id and drive_id != rel:
        try:
            return download_drive_file(str(drive_id), dest)
        except ValueError:
            return None
    return None


def _minimal_document(ruleset: str, scenario_id: str, title: str) -> dict:
    start = STUB_START
    doc = {
        "id": scenario_id,
        "title": title or scenario_id,
        "ruleset": ruleset,
        "setup": "Opening.",
        "starting_location": start,
        "locations": [
            {"id": start, "name": "Starting Place", "exits": [], "features": []},
        ],
        "party": (
            [_default_dicebound_pc()]
            if ruleset == "dicebound"
            else [{"id": "pc", "name": "Adventurer", "kind": "pc"}]
        ),
        "npcs": [],
        "items": [],
        "facts": [],
        "encounters": [],
        "objectives": [],
        "reactions": [],
    }
    return doc


def scan_pack(
    *,
    folder: str = "",
    local_path: str = "",
    ruleset: str = DEFAULT_RULESET,
    token: str | None = None,
    provider_name: str = "scripted",
    model: str | None = None,
    decider_model: str | None = None,
    ollama_url: str | None = None,
    download: bool = True,
) -> dict[str, Any]:
    """Create a staging session and review queue from Drive or local folder."""
    prune_staging()
    session = uuid.uuid4().hex[:12]
    stage = staging_root() / session
    stage.mkdir(parents=True, exist_ok=True)
    meta = {
        "session": session,
        "ruleset": ruleset,
        "folder": folder,
        "local_path": local_path,
        "provider": provider_name,
        "model": model,
    }
    (stage / "meta.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")

    if local_path:
        files = list_local_folder(Path(local_path))
        # Copy into stage for a stable commit root.
        for file in files:
            src = Path(file["local"])
            dest = stage / file["path"]
            dest.parent.mkdir(parents=True, exist_ok=True)
            if not dest.exists():
                shutil.copy2(src, dest)
            file["local"] = str(dest)
    else:
        folder_id = parse_folder_id(folder)
        files = list_drive_folder(folder_id, token=token)
        if download:
            for file in files:
                dest = stage / str(file["path"])
                try:
                    download_drive_file(str(file["id"]), dest, token=token)
                    file["local"] = str(dest)
                except ValueError as err:
                    file["download_error"] = str(err)

    queue = build_queue_from_listing(files, session=session, ruleset=ruleset)
    queue = enrich_queue_with_pdfs(
        queue,
        stage,
        provider_name=provider_name,
        model=model,
        decider_model=decider_model,
        ollama_url=ollama_url,
    )
    (stage / "queue.json").write_text(json.dumps(queue, indent=2), encoding="utf-8")
    return {"ok": True, "session": session, "stage": str(stage), "queue": queue}


def load_queue(session: str) -> dict[str, Any]:
    path = staging_root() / session / "queue.json"
    if not path.is_file():
        raise ValueError(f"Unknown pack session {session}")
    return json.loads(path.read_text(encoding="utf-8"))


def save_queue(session: str, queue: dict[str, Any], *, rebuild_ops: bool = False) -> dict[str, Any]:
    stage = staging_root() / session
    stage.mkdir(parents=True, exist_ok=True)
    if rebuild_ops:
        title = str(queue.get("title") or "Imported Pack")
        setup = ""
        for row in queue.get("rows") or []:
            if row.get("action") == "pdf" and isinstance((row.get("payload") or {}).get("chars"), int):
                setup = f"Imported adventure: {title}"
                break
        ops, kit = heuristic_ops_from_queue(queue, title_hint=title, setup_hint=setup)
        # Keep any existing LLM set-paths (title/setup/voice) when present.
        existing = [
            op for op in (queue.get("ops") or [])
            if isinstance(op, dict) and op.get("op") == "set"
            and op.get("path") in ("title", "setup", "voice", "description", "ruleset")
        ]
        if existing:
            ops = _merge_ops(ops, existing)
        queue["ops"] = ops
        queue["kit"] = kit
        checked = author.apply_scenario_ops(
            ops,
            document=_minimal_document(
                str(queue.get("ruleset") or DEFAULT_RULESET),
                str(queue.get("scenario_id") or kits.slug(title) or "imported-pack"),
                title,
            ),
            commit=False,
        )
        queue["validation_ok"] = bool(checked.get("ok"))
        queue["validation_issues"] = checked.get("issues") or []
    (stage / "queue.json").write_text(json.dumps(queue, indent=2), encoding="utf-8")
    return queue


def create_scenario_file(
    *,
    scenario_id: str,
    title: str,
    ruleset: str,
    scenarios_dir: Path | None = None,
) -> Path:
    """Write a minimal valid scenario YAML and return its path."""
    scenarios_dir = scenarios_dir or paths.scenarios_dir()
    scenarios_dir.mkdir(parents=True, exist_ok=True)
    sid = kits.slug(scenario_id) or "imported-pack"
    path = scenarios_dir / f"{sid}.yaml"
    if path.exists():
        n = 2
        while True:
            candidate = scenarios_dir / f"{sid}-{n}.yaml"
            if not candidate.exists():
                path = candidate
                sid = f"{sid}-{n}"
                break
            n += 1
    doc = _minimal_document(ruleset, sid, title or sid)
    path.write_text(_dump_yaml(doc), encoding="utf-8")
    return path


def _dump_yaml(doc: dict) -> str:
    try:
        import yaml
        return yaml.safe_dump(doc, sort_keys=False, allow_unicode=True)
    except Exception:
        return json.dumps(doc, indent=2)


def commit_pack(
    session: str,
    *,
    queue: dict | None = None,
    scenarios_dir: Path | None = None,
    copy_assets: bool = True,
) -> dict[str, Any]:
    """Create scenario, apply accepted ops, upsert kit, optionally copy assets."""
    stage = staging_root() / session
    queue = queue or load_queue(session)
    ruleset = str(queue.get("ruleset") or DEFAULT_RULESET)
    title = str(queue.get("title") or "Imported Pack")
    scenario_id = str(queue.get("scenario_id") or kits.slug(title) or "imported-pack")
    ops = list(queue.get("ops") or [])
    # Drop disallowed set-paths (id/party live on the stub file).
    ops = [
        op for op in ops
        if not (
            isinstance(op, dict)
            and op.get("op") == "set"
            and op.get("path") in ("id", "party")
        )
    ]
    # Drop only explicitly skipped map/location rows — keep AI-authored places.
    deselected_ids = {
        row["slug"]
        for row in queue.get("rows") or []
        if (not row.get("selected")) and row.get("action") == "location"
    }
    if deselected_ids:
        ops = [
            op for op in ops
            if not (
                isinstance(op, dict)
                and op.get("op") == "upsert"
                and op.get("collection") == "locations"
                and op.get("id") in deselected_ids
            )
        ]

    # Dry-run on an in-memory stub before touching the scenarios shelf.
    preview = author.apply_scenario_ops(
        ops,
        document=_minimal_document(ruleset, scenario_id, title),
        commit=False,
    )
    if not preview.get("ok"):
        return {
            "ok": False,
            "issues": preview.get("issues") or ["Commit failed validation."],
            "scenario_id": scenario_id,
        }

    path = create_scenario_file(
        scenario_id=scenario_id,
        title=title,
        ruleset=ruleset,
        scenarios_dir=scenarios_dir,
    )
    # Re-read id from filename stem if uniquified.
    scenario_id = path.stem
    result = author.apply_scenario_ops(ops, path=str(path), commit=True)
    if not result.get("ok"):
        try:
            path.unlink(missing_ok=True)
        except OSError:
            pass
        return {
            "ok": False,
            "issues": result.get("issues") or ["Commit failed validation."],
            "path": str(path),
            "scenario_id": scenario_id,
        }

    assets_copied = []
    if copy_assets:
        assets_copied = _copy_accepted_assets(queue, stage, path)
        _bind_assets_into_scenario(path, queue)

    kit_summary = _upsert_kit_from_queue(queue, ruleset)

    save_queue(session, queue)
    (stage / "committed").touch()
    return {
        "ok": True,
        "path": str(path),
        "file": path.name,
        "scenario_id": scenario_id,
        "title": title,
        "assets": assets_copied,
        "kit": kit_summary,
        "warnings": result.get("warnings") or [],
    }


def _scenario_shelf(scenario_path: Path, kind: str) -> Path:
    """Return ``{stem}.art`` / ``.locations`` / ``.portraits`` / ``.audio`` / ``.docs``."""
    return scenario_path.with_suffix("").parent / f"{scenario_path.stem}.{kind}"


def _copy_accepted_assets(queue: dict, stage: Path, scenario_path: Path) -> list[str]:
    """Copy accepted media into scenario shelves and record ``file|name`` refs on rows."""
    copied = []
    for row in queue.get("rows") or []:
        if not row.get("selected"):
            continue
        action = str(row.get("action") or "")
        kind = str(row.get("kind") or "")
        if action not in ("asset", "location", "puzzle", "kit", "fact", "doc", "pdf"):
            continue
        src = _ensure_local_file(row, stage)
        if src is None or not src.is_file():
            continue
        ext = src.suffix.lower()
        shelf = "art"
        if action == "location" and ext in IMAGE_EXT:
            shelf = "locations"
        elif kind == "portraits" and ext in IMAGE_EXT:
            shelf = "portraits"
        elif action in ("fact", "doc") and (ext in DOC_EXT or ext in IMAGE_EXT):
            # Handout PDFs and extracted handout images land in `.docs`.
            shelf = "docs"
        elif ext in AUDIO_EXT:
            shelf = "audio"
        elif ext not in IMAGE_EXT and ext not in AUDIO_EXT and ext not in DOC_EXT:
            continue
        elif action == "pdf":
            # Keep the source PDF beside the scenario for reference.
            shelf = "docs"

        dest_dir = _scenario_shelf(scenario_path, shelf)
        dest_dir.mkdir(parents=True, exist_ok=True)
        # Prefer slug-named media for location/portrait binding.
        if action in ("location",) and ext in IMAGE_EXT:
            dest_name = f"{row.get('slug') or src.stem}{ext}"
        elif kind == "portraits" and ext in IMAGE_EXT:
            dest_name = f"{row.get('slug') or src.stem}{ext}"
        else:
            dest_name = src.name
        dest = dest_dir / dest_name
        shutil.copy2(src, dest)
        copied.append(str(dest))
        ref = f"{scenario_path.name}|{dest_name}"
        row["payload"] = {
            **(row.get("payload") or {}),
            "art": ref if ext in IMAGE_EXT else (row.get("payload") or {}).get("art"),
            "file": ref,
            "shelf": shelf,
        }
        # Also mirror location maps into .art for board/cover pickers.
        if shelf == "locations" and ext in IMAGE_EXT:
            art_dir = _scenario_shelf(scenario_path, "art")
            art_dir.mkdir(parents=True, exist_ok=True)
            mirror = art_dir / dest_name
            if not mirror.exists():
                shutil.copy2(src, mirror)
                copied.append(str(mirror))
    return copied


def _bind_assets_into_scenario(scenario_path: Path, queue: dict) -> None:
    """Write art/portrait/cover refs from accepted rows into the scenario YAML."""
    try:
        import yaml
    except Exception:
        return
    try:
        doc = yaml.safe_load(scenario_path.read_text(encoding="utf-8")) or {}
    except Exception:
        return
    if not isinstance(doc, dict):
        return

    locations = {
        str(row.get("id")): row
        for row in (doc.get("locations") or [])
        if isinstance(row, dict) and row.get("id")
    }
    npcs = {
        str(row.get("id")): row
        for row in (doc.get("npcs") or [])
        if isinstance(row, dict) and row.get("id")
    }
    cover = str(doc.get("art") or "").strip()

    for row in queue.get("rows") or []:
        if not row.get("selected"):
            continue
        payload = row.get("payload") or {}
        ref = str(payload.get("art") or payload.get("file") or "").strip()
        if not ref:
            continue
        action = str(row.get("action") or "")
        kind = str(row.get("kind") or "")
        slug = str(row.get("slug") or "")
        if action == "location" and slug in locations:
            locations[slug]["art"] = ref
            if not cover:
                cover = ref
        elif kind == "portraits" and slug in npcs:
            npcs[slug]["portrait"] = ref
        elif action == "asset" and kind in ("art", "portraits") and not cover:
            cover = ref
        elif action == "kit" and kind == "npcs" and slug in npcs and payload.get("art"):
            npcs[slug]["portrait"] = ref

    if cover:
        doc["art"] = cover
    if locations:
        doc["locations"] = list(locations.values()) if len(locations) == len(doc.get("locations") or []) else doc.get("locations")
        # Preserve order from document while applying art.
        ordered = []
        for row in doc.get("locations") or []:
            if isinstance(row, dict) and row.get("id") in locations:
                ordered.append(locations[row["id"]])
            elif isinstance(row, dict):
                ordered.append(row)
        doc["locations"] = ordered
    if npcs:
        ordered = []
        for row in doc.get("npcs") or []:
            if isinstance(row, dict) and row.get("id") in npcs:
                ordered.append(npcs[row["id"]])
            elif isinstance(row, dict):
                ordered.append(row)
        doc["npcs"] = ordered

    scenario_path.write_text(_dump_yaml(doc), encoding="utf-8")


def _upsert_kit_from_queue(queue: dict, ruleset: str) -> dict[str, Any]:
    draft_kit = queue.get("kit") if isinstance(queue.get("kit"), dict) else {}
    # Seed templates from selected kit rows.
    tables = dict(draft_kit.get("tables") or {})
    selected_kit = False
    for row in queue.get("rows") or []:
        if not row.get("selected") or row.get("action") != "kit":
            continue
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        if payload.get("encounter"):
            continue
        selected_kit = True
        kind = str(row.get("kind") or "items")
        bucket = tables.setdefault(kind, {})
        if not isinstance(bucket, dict):
            bucket = {}
            tables[kind] = bucket
        slug = str(row.get("slug") or "entry")
        # Preserve rich appendix enemy/item payloads already in draft_kit.
        existing = None
        for source in (tables.get(kind), draft_kit.get(kind), (draft_kit.get("tables") or {}).get(kind)):
            if isinstance(source, dict) and isinstance(source.get(slug), dict):
                existing = source[slug]
                break
        if existing and (existing.get("hp") is not None or existing.get("attack_table") or existing.get("effect")):
            bucket[slug] = existing
            continue
        entry = {
            "id": slug,
            "name": row.get("label") or slug,
            "notes": f"Imported from {row.get('source')}",
            "summary": f"Imported from {row.get('source')}",
        }
        if kind == "enemies":
            for key in ("hp", "ac", "to_hit", "damage", "max_hp", "tier", "attack_table"):
                if payload.get(key) is not None:
                    entry[key] = payload[key]
        bucket[slug] = entry
    # Also count non-empty draft tables (LLM kit drafts).
    has_entries = any(
        isinstance(table, dict) and table for table in tables.values()
    ) or any(
        isinstance(draft_kit.get(kind), dict) and draft_kit.get(kind)
        for kind in kits.BUILTIN_KINDS
    )
    if not selected_kit and not has_entries:
        return {"ok": True, "skipped": True, "kinds": []}

    kinds = list(draft_kit.get("kinds") or [])
    # Ensure kinds exist for custom tables.
    have = {k.get("id") for k in kinds if isinstance(k, dict)}
    for kind in tables:
        if kind not in have and kind not in kits.BUILTIN_KINDS:
            kinds.append({
                "id": kind,
                "label": kind.replace("-", " ").title(),
                "editor": "generic",
                "fields": ["summary", "notes", "art"],
            })
    merged = {
        "kinds": kinds,
        "tables": tables,
        **{
            k: v
            for k, v in (draft_kit.items() if isinstance(draft_kit, dict) else [])
            if k in kits.BUILTIN_KINDS
        },
    }
    # Promote builtin tables to top-level keys normalize_kit expects.
    for kind in kits.BUILTIN_KINDS:
        if kind in tables and isinstance(tables.get(kind), dict):
            merged[kind] = {**(merged.get(kind) or {}), **tables.pop(kind)}
    merged["tables"] = tables

    try:
        profile = profile_for(ruleset, book=True)
    except Exception:
        return {"ok": False, "error": f"ruleset {ruleset} not found"}
    existing = kits.normalize_kit(profile.get("kit"))
    for kind, table in (merged.get("tables") or {}).items():
        if isinstance(table, dict):
            existing.setdefault("tables", {})[kind] = {
                **(existing.get("tables") or {}).get(kind, {}),
                **table,
            }
    for kind in kits.BUILTIN_KINDS:
        if isinstance(merged.get(kind), dict) and merged.get(kind):
            existing[kind] = {**existing.get(kind, {}), **merged[kind]}
    # Merge kind specs.
    by_id = {row["id"]: row for row in existing.get("kinds") or [] if isinstance(row, dict)}
    for row in kinds:
        if isinstance(row, dict) and row.get("id"):
            by_id[row["id"]] = row
    existing["kinds"] = list(by_id.values())
    existing = kits.normalize_kit(existing)
    try:
        save_profile({"id": ruleset, "revision": profile.get("revision"), "kit": existing})
    except Exception as err:
        return {"ok": False, "error": str(err)}
    return {"ok": True, "kinds": [k["id"] for k in existing.get("kinds") or []]}


def main(argv: list[str] | None = None) -> None:
    import sys
    argv = list(sys.argv[1:] if argv is None else argv)
    if not argv:
        raise SystemExit(
            "usage: python -m dmcore.pack_import "
            "(--scan|--commit|--load) ..."
        )
    payload = {}
    if not sys.stdin.isatty():
        try:
            payload = json.load(sys.stdin)
        except json.JSONDecodeError:
            payload = {}
    cmd = argv[0]
    if cmd == "--scan":
        result = scan_pack(
            folder=str(payload.get("folder") or ""),
            local_path=str(payload.get("local_path") or ""),
            ruleset=str(payload.get("ruleset") or DEFAULT_RULESET),
            token=payload.get("token"),
            provider_name=str(payload.get("provider") or "scripted"),
            model=(str(payload["model"]) if payload.get("model") else None),
            decider_model=(str(payload["decider"]) if payload.get("decider") else None),
            ollama_url=(str(payload["ollama_url"]) if payload.get("ollama_url") else None),
            download=bool(payload.get("download", True)),
        )
        json.dump(result, sys.stdout)
        return
    if cmd == "--load":
        session = str(payload.get("session") or "")
        json.dump({"ok": True, "queue": load_queue(session)}, sys.stdout)
        return
    if cmd == "--save-queue":
        session = str(payload.get("session") or "")
        queue = payload.get("queue")
        if not isinstance(queue, dict):
            raise SystemExit("queue mapping required")
        rebuilt = bool(payload.get("rebuild_ops"))
        json.dump(
            {"ok": True, "queue": save_queue(session, queue, rebuild_ops=rebuilt)},
            sys.stdout,
        )
        return
    if cmd == "--commit":
        session = str(payload.get("session") or "")
        queue = payload.get("queue") if isinstance(payload.get("queue"), dict) else None
        result = commit_pack(session, queue=queue)
        json.dump(result, sys.stdout)
        return
    raise SystemExit(f"unknown command {cmd}")


if __name__ == "__main__":
    main()
