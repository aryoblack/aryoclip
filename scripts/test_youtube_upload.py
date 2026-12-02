"""Tests for YouTube OAuth 2.0 & Resumable Upload endpoints."""
import os
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-yt-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from routers import youtube  # noqa: E402


def test_youtube_oauth_and_upload():
    config.DATA = DATA_DIR
    db.init()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r0 = client.get("/youtube/status", headers=h)
    assert r0.status_code == 200 and r0.json()["configured"] is False

    r_cfg = client.post(
        "/youtube/config",
        json={"client_id": "1234567890-abc.apps.googleusercontent.com", "client_secret": "GOCSPX-secret-test"},
        headers=h,
    )
    assert r_cfg.status_code == 200 and r_cfg.json()["configured"] is True
    assert "GOCSPX-secret-test" not in r_cfg.text

    r_st = client.get("/youtube/status", headers=h)
    assert r_st.status_code == 200 and r_st.json()["configured"] is True and r_st.json()["connected"] is False

    r_auth = client.post("/youtube/auth/start", headers=h)
    assert r_auth.status_code == 200
    assert "accounts.google.com/o/oauth2/v2/auth" in r_auth.json()["auth_url"]

    # Seed fake token + dummy rendered video file
    creds = youtube._load_creds()
    creds["refresh_token"] = "1//fake-refresh"
    creds["access_token"] = "ya29.fake-access"
    creds["expires_at"] = time.time() + 3600
    creds["channel_id"] = "UC_TEST"
    creds["channel_title"] = "Aryo Coding"
    youtube._save_creds(creds)

    video_file = DATA_DIR / "clip.mp4"
    video_file.write_bytes(b"FAKE_MP4_DATA")

    sid = db.new_id()
    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", str(video_file), "Sesi YT", 20.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), now, now),
    )
    conn.execute(
        """INSERT INTO clips (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, hook_title, social_caption, format, status, output_path, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (cid, sid, 1, 0.0, 10.0, 92, 92, 92, 92, "Momen Viral", "Caption keren #ai", "face916", "done", str(video_file), now, now),
    )
    conn.commit()

    orig_upload = youtube._upload_video_file
    captured = {}

    def fake_upload(fp, tok, title, description, tags, privacy_status, category_id, publish_at):
        captured["title"] = title
        captured["privacy_status"] = privacy_status
        return {"id": "dQw4w9WgXcQ"}

    youtube._upload_video_file = fake_upload
    try:
        r_up = client.post(
            "/youtube/upload",
            json={"clip_id": cid, "privacy_status": "private"},
            headers=h,
        )
        assert r_up.status_code == 200
        assert r_up.json()["url"] == "https://youtu.be/dQw4w9WgXcQ"
        assert "#Shorts" in captured["title"]
    finally:
        youtube._upload_video_file = orig_upload

    r_list = client.get(f"/youtube/uploads?clip_id={cid}", headers=h)
    assert r_list.status_code == 200 and len(r_list.json()["uploads"]) == 1

    r_disc = client.post("/youtube/disconnect", headers=h)
    assert r_disc.status_code == 200 and r_disc.json()["connected"] is False
    print("[OK] YouTube OAuth config, auth start, upload, history, and disconnect")


if __name__ == "__main__":
    test_youtube_oauth_and_upload()
    db.close_all()
    print("SEMUA TEST YOUTUBE UPLOAD LULUS.")
