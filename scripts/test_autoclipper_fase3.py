"""Unit & integration tests for AI Auto Clipper — Fase 3 (Clip Selector & Metadata Generator)."""
import json
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f3-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from autoclipper import ai_analyzer, clip_selector, metadata_generator  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def _seed_analysis() -> tuple[str, str]:
    sid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES ('%s', 'file', 'C:/dummy.mp4', 'Strategi Konten', 180.0, 'groq', 'llama-3.3-70b-versatile', 'offline', '%s', 'done', '%s', '%s')"""
        % (sid, str(DATA_DIR).replace("\\", "/"), now, now)
    )
    segs = [
        {"s": 0.0, "e": 14.0, "text": "Jangan upload video panjang tanpa hook tiga detik pertama!"},
        {"s": 14.0, "e": 28.0, "text": "Penonton memutuskan lanjut atau scroll hanya dalam hitungan detik."},
        {"s": 28.0, "e": 45.0, "text": "Gunakan pertanyaan tajam atau angka mengejutkan di awal klip."},
        {"s": 60.0, "e": 85.0, "text": "Selain hook, pastikan pencahayaan dan audio jernih agar retensi naik."},
    ]
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", "[]", json.dumps(segs), now),
    )
    conn.commit()
    a = ai_analyzer.analyze_session(sid)
    return sid, a["id"]


def test_fase3_selector_and_metadata():
    config.DATA = DATA_DIR
    db.init()
    sid, aid = _seed_analysis()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # 1. Select clips via API (with duration bounds & duplicate guard)
    r_sel = client.post(
        f"/api/autoclipper/v1/analyses/{aid}/select-clips",
        json={"min_duration_s": 20, "max_duration_s": 45, "output_limit": 2, "use_ai_scoring": False},
        headers=h,
    )
    assert r_sel.status_code == 200
    cands = r_sel.json()["candidates"]
    non_dup = [c for c in cands if c["is_duplicate"] == 0]
    assert 1 <= len(non_dup) <= 2
    assert non_dup[0]["total_score"] >= non_dup[-1]["total_score"]
    first_id = non_dup[0]["id"]
    print(f"[OK] Clip Selector ({len(non_dup)} non-duplicate ranked candidates)")

    # 2. Generate Metadata
    r_meta = client.post(
        f"/api/autoclipper/v1/candidates/{first_id}/metadata",
        json={"language": "id"},
        headers=h,
    )
    assert r_meta.status_code == 200
    meta = r_meta.json()["metadata"]
    assert meta["title"] and meta["caption"] and len(meta["hashtags"]) >= 1 and meta["thumbnail_text"]
    print("[OK] AI Metadata Generator (title, caption, hashtags, description, cta, thumbnail_text)")

    # 3. Promote candidate to existing `clips` table
    r_prom = client.post(
        f"/api/autoclipper/v1/candidates/{first_id}/promote",
        json={"format_type": "face916"},
        headers=h,
    )
    assert r_prom.status_code == 200
    clip = r_prom.json()["clip"]
    assert clip["session_id"] == sid and clip["status"] == "pending"
    print("[OK] Promote candidate to existing `clips` table")


if __name__ == "__main__":
    test_fase3_selector_and_metadata()
    db.close_all()
    print("SEMUA TEST FASE 3 AUTO CLIPPER LULUS.")
