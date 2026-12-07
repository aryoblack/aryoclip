"""Integration tests for AI Auto Clipper — Fase 7 (Publishing Center)."""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f7-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import keys  # noqa: E402
import server  # noqa: E402
from autoclipper import publishing  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase7_publishing():
    config.DATA = DATA_DIR
    db.init()
    prev_web = keys.WEB
    keys.WEB = True

    try:
        out_mp4 = DATA_DIR / "pub_valid.mp4"
        subprocess.run(
            [
                str(config.FFMPEG), "-y",
                "-f", "lavfi", "-i", "color=c=0x115E59:s=1080x1920:r=24:d=4",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=4",
                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-shortest", str(out_mp4),
            ],
            check=True, capture_output=True,
        )

        sid = db.new_id()
        clip_id = db.new_id()
        now = db.now()
        conn = db.conn()
        conn.execute(
            """INSERT INTO sessions
               (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
               VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
            (sid, "file", str(out_mp4), "Pub Session", 4.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), "done", now, now),
        )
        conn.execute(
            "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
            (sid, "faster-whisper:small", json.dumps([{"t": "Ok", "s": 0.1, "e": 0.4, "p": 0.99}]), "[]", now),
        )
        conn.execute(
            """INSERT INTO clips
               (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value,
                hook_title, format, subtitle_on, status, output_path, created_at, updated_at)
               VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
            (clip_id, sid, 1, 0.0, 4.0, 90, 90, 90, 90, "Publish Hook", "face916", 1, "done", str(out_mp4), now, now),
        )
        conn.commit()

        client = TestClient(server.app)
        h = {"X-AryoClip-Token": server.TOKEN}

        # 1. Connect TikTok account (token stored in keyring/keys, NOT in SQLite)
        ra = client.post(
            "/api/autoclipper/v1/publishing/accounts",
            json={"platform": "tiktok", "account_label": "@aryotest", "access_token": "secret-tok-123"},
            headers=h,
        )
        assert ra.status_code == 200
        acc = ra.json()["account"]
        assert "secret-tok-123" not in json.dumps(acc)
        assert keys.get(acc["keyring_ref"]) == "secret-tok-123"
        print("[OK] OAuth account ref stored in SQLite, token isolated in keys.py")

        # 2. Enqueue publish job with mocked TikTok publisher (first attempt fails, second succeeds -> retry!)
        calls = {"n": 0}

        def _flaky_tiktok(vp, tok, payload):
            calls["n"] += 1
            if calls["n"] == 1:
                raise RuntimeError("temporary 503")
            return "tt_pub_999", 200

        with patch.object(publishing, "_publish_tiktok", _flaky_tiktok):
            publishing.start_publish_worker()
            rj = client.post(
                "/api/autoclipper/v1/publishing/jobs",
                json={"clip_id": clip_id, "account_id": acc["id"], "payload": {"title": "Test"}, "max_attempts": 3},
                headers=h,
            )
            assert rj.status_code == 200
            jid = rj.json()["job"]["id"]

            # Duplicate publishing protection (same clip + account)
            rdup = client.post(
                "/api/autoclipper/v1/publishing/jobs",
                json={"clip_id": clip_id, "account_id": acc["id"], "payload": {"title": "Test"}},
                headers=h,
            )
            assert rdup.status_code == 400
            print("[OK] Duplicate publishing protection (idempotency_key)")

            for _ in range(30):
                jobs = client.get("/api/autoclipper/v1/publishing/jobs", headers=h).json()["jobs"]
                cur = next(j for j in jobs if j["id"] == jid)
                if cur["status"] in ("completed", "failed"):
                    break
                time.sleep(0.2)
            assert cur["status"] == "completed" and cur["attempts"] == 2

            logs = client.get(f"/api/autoclipper/v1/publishing/jobs/{jid}/logs", headers=h).json()["logs"]
            assert len(logs) >= 3
            print("[OK] Persistent Publish Queue + Auto-Retry + Logs")
    finally:
        keys.WEB = prev_web


if __name__ == "__main__":
    test_fase7_publishing()
    db.close_all()
    print("SEMUA TEST FASE 7 AUTO CLIPPER LULUS.")
