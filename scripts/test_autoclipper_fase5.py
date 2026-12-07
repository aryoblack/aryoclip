"""Integration tests for AI Auto Clipper — Fase 5 (Campaign Manager)."""
import json
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f5-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase5_campaign_manager():
    config.DATA = DATA_DIR
    db.init()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}
    base = "/api/autoclipper/v1"

    # 1. Create Campaign + Rules
    rc = client.post(
        f"{base}/campaigns",
        json={
            "name": "Podcast Harian",
            "status": "active",
            "target_platforms": ["youtube", "tiktok"],
            "output_limit": 2,
            "rules": {
                "min_duration_s": 15,
                "max_duration_s": 45,
                "required_hashtags": ["#aryoclip", "#shorts"],
                "required_mentions": ["@aryocoding"],
                "editing_rules": {"template_id": "ac-tpl-clean"},
            },
        },
        headers=h,
    )
    assert rc.status_code == 200
    cid = rc.json()["campaign"]["id"]

    # 2. Add Source + Update + List
    rs = client.post(
        f"{base}/campaigns/{cid}/sources",
        json={"source_type": "url", "source_uri": "https://youtube.com/watch?v=demo", "license_verified": True},
        headers=h,
    )
    assert rs.status_code == 200
    src_id = rs.json()["source"]["id"]

    ru = client.put(f"{base}/campaigns/{cid}", json={"status": "paused"}, headers=h)
    assert ru.status_code == 200 and ru.json()["campaign"]["status"] == "paused"
    print("[OK] Campaign CRUD + Rules + Sources")

    # 3. Run Campaign pipeline on a session with transcript
    sid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", "C:/dummy.mp4", "Sesi Campaign", 90.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), "done", now, now),
    )
    segs = [
        {"s": 0.0, "e": 16.0, "text": "Cara bangun konsistensi tanpa burnout setiap pagi."},
        {"s": 16.0, "e": 34.0, "text": "Fokus pada satu prioritas utama sebelum membuka media sosial."},
    ]
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", "[]", json.dumps(segs), now),
    )
    conn.commit()

    rr = client.post(f"{base}/campaigns/{cid}/run", json={"session_id": sid, "language": "id"}, headers=h)
    assert rr.status_code == 200
    data = rr.json()
    assert data["candidates_count"] >= 1 and len(data["clips"]) >= 1
    assert data["clips"][0]["title_overlay"] == 0  # from ac-tpl-clean
    print("[OK] Campaign Pipeline Run (Analyze -> Select -> Metadata -> Promote + Template)")

    # Cleanup source & campaign
    assert client.delete(f"{base}/campaigns/{cid}/sources/{src_id}", headers=h).status_code == 200
    assert client.delete(f"{base}/campaigns/{cid}", headers=h).status_code == 200


if __name__ == "__main__":
    test_fase5_campaign_manager()
    db.close_all()
    print("SEMUA TEST FASE 5 AUTO CLIPPER LULUS.")
