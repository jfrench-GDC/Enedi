"""Claimable multiplayer seats (D-014b).

Scenario ``party`` members (entities with ``kind == "pc"``) are seats. Players
join via a shared join token (QR), then claim an open seat. The claim cookie
binds that browser to the seat until the GM releases it or the campaign resets.

``reclaim_id`` (the ``dm_claim`` cookie value) lets the *same* browser refresh
or reconnect without losing the seat. It is not a short-lived OTP: anyone who
steals that cookie can hold the seat until the host releases it. Prefer rotating
the guest invite token (and releasing seats) if an invite leaked; a future
short-lived claim code would trade UX friction for tighter reclaim windows.
"""
from __future__ import annotations

import json
import hashlib
import secrets
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .state import Campaign

SEAT_COOKIE = "dm_seat"
CLAIM_COOKIE = "dm_claim"


def campaign_sidecar(store_path: str | None, campaign_id: str, filename: str) -> Path | None:
    if not store_path or store_path == ":memory:":
        return None
    store = Path(store_path).resolve()
    scope = hashlib.sha256(campaign_id.encode()).hexdigest()
    return store.with_name(store.name + ".campaigns") / scope / filename


@dataclass
class SeatClaim:
    seat_id: str
    claim_id: str
    label: str = ""


@dataclass
class SeatRegistry:
    """In-memory seat claims, optionally persisted beside the SQLite store."""

    claims: dict[str, SeatClaim] = field(default_factory=dict)  # seat_id -> claim
    path: Path | None = None

    @classmethod
    def for_store(cls, store_path: str | None, campaign_id: str) -> "SeatRegistry":
        path = campaign_sidecar(store_path, campaign_id, "seats.json")
        reg = cls(path=path)
        reg.load()
        return reg

    def load(self) -> None:
        if self.path is None or not self.path.exists():
            return
        try:
            raw = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return
        rows = raw.get("claims") if isinstance(raw, dict) else None
        if not isinstance(rows, dict):
            return
        out: dict[str, SeatClaim] = {}
        for seat_id, row in rows.items():
            if not isinstance(row, dict):
                continue
            claim_id = str(row.get("claim_id") or "").strip()
            if not claim_id:
                continue
            out[str(seat_id)] = SeatClaim(
                seat_id=str(seat_id),
                claim_id=claim_id,
                label=str(row.get("label") or ""),
            )
        self.claims = out

    def save(self) -> None:
        if self.path is None:
            return
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            payload = {
                "claims": {
                    sid: {"claim_id": c.claim_id, "label": c.label}
                    for sid, c in self.claims.items()
                }
            }
            self.path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
        except OSError:
            pass

    def clear(self) -> None:
        self.claims.clear()
        self.save()

    def prune_unknown(self, party_ids: set[str]) -> None:
        stale = [sid for sid in self.claims if sid not in party_ids]
        for sid in stale:
            del self.claims[sid]
        if stale:
            self.save()

    def party_entities(self, campaign: "Campaign") -> list:
        return sorted(
            (e for e in campaign.entities.values() if e.kind == "pc"),
            key=lambda e: (e.name.lower(), e.id),
        )

    def roster(self, campaign: "Campaign", *, reveal_claims: bool = False) -> list[dict]:
        rows = []
        for e in self.party_entities(campaign):
            claim = self.claims.get(e.id)
            row = {
                "id": e.id,
                "name": e.name,
                "open": claim is None,
                "filled": claim is not None,
            }
            if claim is not None:
                row["label"] = claim.label or e.name
            if reveal_claims and claim is not None:
                row["claim_id"] = claim.claim_id
            rows.append(row)
        return rows

    def claim(self, seat_id: str, campaign: "Campaign",
              *, label: str = "", reclaim_id: str | None = None) -> SeatClaim:
        party = {e.id: e for e in self.party_entities(campaign)}
        if seat_id not in party:
            raise KeyError("no such seat")
        existing = self.claims.get(seat_id)
        if existing is not None:
            if reclaim_id and secrets.compare_digest(existing.claim_id, reclaim_id):
                return existing
            raise PermissionError("seat taken")
        claim = SeatClaim(
            seat_id=seat_id,
            claim_id=secrets.token_urlsafe(12),
            label=(label or party[seat_id].name).strip(),
        )
        self.claims[seat_id] = claim
        self.save()
        return claim

    def release(self, seat_id: str) -> bool:
        if seat_id not in self.claims:
            return False
        del self.claims[seat_id]
        self.save()
        return True

    def verify(self, seat_id: str | None, claim_id: str | None) -> bool:
        if not seat_id or not claim_id:
            return False
        existing = self.claims.get(seat_id)
        if existing is None:
            return False
        return secrets.compare_digest(existing.claim_id, claim_id)

    def auto_solo(self, campaign: "Campaign") -> SeatClaim | None:
        """When there is exactly one party seat, claim it for a solo phone."""
        party = self.party_entities(campaign)
        if len(party) != 1:
            return None
        seat = party[0]
        existing = self.claims.get(seat.id)
        if existing is not None:
            return existing
        return self.claim(seat.id, campaign, label=seat.name)
