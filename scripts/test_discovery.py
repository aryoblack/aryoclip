"""Tests for Viral Radar / Trending Discovery, custom niches, and CC-BY clippable filter."""
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))
os.environ["ARYOCLIP_DATA"] = tempfile.mkdtemp(prefix="aryoclip-disc-")

import db  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from routers import discovery  # noqa: E402


def test_discovery():
    db.init()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_add = client.post(
        "/discovery/niches",
        json={"label": "Kuliner Nusantara", "query": "kuliner street food indonesia"},
        headers=h,
    )
    assert r_add.status_code == 200
    custom_id = r_add.json()["niche"]["id"]

    r_niches = client.get("/discovery/niches", headers=h)
    assert r_niches.status_code == 200
    assert any(n["id"] == custom_id and n["builtin"] is False for n in r_niches.json()["niches"])

    orig_extract = discovery._extract_yt_search
    discovery._CACHE.clear()
    seen_args = {}

    def fake_extract(q, n, clippable_only=False):
        seen_args["q"] = q
        seen_args["clippable_only"] = clippable_only
        return [
            {
                "id": "vid_short",
                "title": "Short Clip",
                "duration": 45,
                "view_count": 900000,
                "channel": "ShortsCh",
            },
            {
                "id": "vid_viral",
                "title": "Kuliner Street Food CC BY",
                "duration": 1800,
                "view_count": 450000,
                "channel": "Aryo Coding",
            },
            {
                "id": "vid_mid",
                "title": "Kuliner Lokal",
                "duration": 240,
                "view_count": 12000,
                "channel": "DevCh",
            },
        ]

    discovery._extract_yt_search = fake_extract
    try:
        r_tr = client.get(f"/discovery/trending?niche={custom_id}&min_dur=180&clippable_only=1", headers=h)
        assert r_tr.status_code == 200
        assert seen_args["q"] == "kuliner street food indonesia"
        assert seen_args["clippable_only"] is True
        items = r_tr.json()["items"]
        assert len(items) == 2
        assert items[0]["id"] == "vid_viral"
        assert items[0]["clippable"] is True
        assert "Creative Commons" in items[0]["license_note"]
    finally:
        discovery._extract_yt_search = orig_extract

    r_q = client.post(
        "/discovery/queue",
        json={"urls": ["https://www.youtube.com/watch?v=vid_viral"], "format": "face916"},
        headers=h,
    )
    assert r_q.status_code == 200
    data = r_q.json()
    assert len(data.get("sessions") or data.get("session_ids") or []) == 1

    r_del = client.delete(f"/discovery/niches/{custom_id}", headers=h)
    assert r_del.status_code == 200
    print("[OK] Custom niches CRUD, CC-BY clippable filter, and 1-click queue")


if __name__ == "__main__":
    test_discovery()
    db.close_all()
    print("SEMUA TEST VIRAL DISCOVERY LULUS.")
