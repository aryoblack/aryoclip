"""Integration tests for AI Auto Clipper — Fase 4 (Auto Editor Enhancements)."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f4-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase4_auto_editor():
    config.DATA = DATA_DIR
    db.init()
    styles.seed()

    # Generate a real 4s test video with audio
    src_mp4 = DATA_DIR / "src_test.mp4"
    subprocess.run(
        [
            str(config.FFMPEG), "-y",
            "-f", "lavfi", "-i", "color=c=0x115E59:s=1280x720:r=24:d=4",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=4",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-shortest", str(src_mp4),
        ],
        check=True, capture_output=True,
    )

    sid = db.new_id()
    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, width, height, fps, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", str(src_mp4), "Auto Edit Test", 4.0, 1280, 720, 24.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), "done", now, now),
    )
    words = [
        {"t": "Halo", "s": 0.2, "e": 0.6, "p": 0.99},
        {"t": "AryoClip", "s": 0.7, "e": 1.3, "p": 0.99},
        {"t": "Auto", "s": 1.4, "e": 1.8, "p": 0.99},
        {"t": "Clipper", "s": 1.9, "e": 2.5, "p": 0.99},
    ]
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", json.dumps(words), "[]", now),
    )
    conn.execute(
        """INSERT INTO clips
           (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value,
            hook_title, format, status, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (cid, sid, 1, 0.0, 3.5, 90, 90, 88, 92, "RAHASIA AUTO CLIP", "face916", "pending", now, now),
    )
    conn.commit()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # 1. List built-in clip templates
    r_tpl = client.get("/api/autoclipper/v1/templates", headers=h)
    assert r_tpl.status_code == 200 and len(r_tpl.json()["templates"]) >= 4
    print(f"[OK] {len(r_tpl.json()['templates'])} Built-in Clip Templates")

    # 2. Run auto-edit with Story Blur Background (9:16 + subtitle + thumbnail)
    r_ed = client.post(
        f"/api/autoclipper/v1/clips/{cid}/auto-edit",
        json={"template_id": "ac-tpl-blur", "generate_thumb": True, "thumb_text": "RAHASIA AUTO CLIP"},
        headers=h,
    )
    assert r_ed.status_code == 200, r_ed.text
    clip = r_ed.json()["clip"]
    assert clip["status"] == "done"
    assert Path(clip["output_path"]).is_file()
    assert Path(clip["thumb_path"]).is_file()

    # Verify 1080x1920 via ffprobe
    pr = subprocess.run(
        [str(config.FFPROBE), "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", clip["output_path"]],
        capture_output=True, text=True, check=True,
    )
    assert "1080,1920" in pr.stdout, pr.stdout
    print("[OK] Auto Editor 9:16 (1080x1920) FFmpeg render + high-CTR thumbnail")


if __name__ == "__main__":
    test_fase4_auto_editor()
    db.close_all()
    print("SEMUA TEST FASE 4 AUTO CLIPPER LULUS.")
