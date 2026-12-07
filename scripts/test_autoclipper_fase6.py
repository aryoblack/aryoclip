"""Integration tests for AI Auto Clipper — Fase 6 (Quality Control)."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f6-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from autoclipper import campaign  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase6_quality_control():
    config.DATA = DATA_DIR
    db.init()

    # Render a valid 1080x1920 MP4 with audio
    out_mp4 = DATA_DIR / "qc_valid.mp4"
    subprocess.run(
        [
            str(config.FFMPEG), "-y",
            "-f", "lavfi", "-i", "color=c=0x0D9488:s=1080x1920:r=24:d=5",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=5",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-shortest", str(out_mp4),
        ],
        check=True, capture_output=True,
    )

    camp = campaign.create_campaign({
        "name": "QC Campaign",
        "rules": {
            "min_duration_s": 3,
            "max_duration_s": 60,
            "required_hashtags": ["#aryoclip"],
            "required_mentions": ["@aryocoding"],
            "qc_strict": True,
        },
    })
    cid_camp = camp["id"]

    sid = db.new_id()
    clip_id = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", str(out_mp4), "QC Session", 5.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), "done", now, now),
    )
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", json.dumps([{"t": "Tes", "s": 0.2, "e": 0.6, "p": 0.99}]), "[]", now),
    )
    conn.execute(
        """INSERT INTO clips
           (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value,
            hook_title, social_caption, format, subtitle_on, status, output_path, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (clip_id, sid, 1, 0.0, 5.0, 90, 90, 90, 90, "QC Hook", "Mantap #aryoclip @aryocoding", "face916", 1, "done", str(out_mp4), now, now),
    )
    conn.commit()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # 1. Passing QC
    r_pass = client.post(f"/api/autoclipper/v1/clips/{clip_id}/qc", json={"campaign_id": cid_camp}, headers=h)
    assert r_pass.status_code == 200
    qc_ok = r_pass.json()["qc"]
    assert qc_ok["passed"] is True and qc_ok["file_hash"]
    print("[OK] Quality Control PASS (integrity, stream, audio, resolution, duration, subtitle, campaign rules)")

    # 2. Failing QC (missing required hashtag + missing file)
    bad_clip = db.new_id()
    db.conn().execute(
        """INSERT INTO clips
           (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value,
            hook_title, social_caption, format, subtitle_on, status, output_path, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (bad_clip, sid, 2, 0.0, 5.0, 80, 80, 80, 80, "Bad Clip", "Tanpa tag", "face916", 1, "pending", "", now, now),
    )
    db.conn().commit()

    r_fail = client.post(f"/api/autoclipper/v1/clips/{bad_clip}/qc", json={"campaign_id": cid_camp}, headers=h)
    assert r_fail.status_code == 200
    qc_bad = r_fail.json()["qc"]
    assert qc_bad["passed"] is False and len(qc_bad["errors"]) >= 2
    print("[OK] Quality Control FAIL detection (missing file & missing campaign hashtag/mention)")


if __name__ == "__main__":
    test_fase6_quality_control()
    db.close_all()
    print("SEMUA TEST FASE 6 AUTO CLIPPER LULUS.")
