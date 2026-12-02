"""Tests for Karaoke & Pill caption styles, ASS/VTT/SRT offset+keywords, and social-pack."""
import json
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))
os.environ["ARYOCLIP_DATA"] = tempfile.mkdtemp(prefix="aryoclip-capplus-")

import captions  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_captions_plus():
    db.init()
    styles.seed()

    karaoke_st = styles.get("builtin-karaoke-emas")
    pill_st = styles.get("builtin-studio-pill")
    assert karaoke_st and karaoke_st["animation"] == "karaoke"
    assert pill_st and pill_st["box"] == 1

    words = [
        {"t": "Belajar", "s": 0.2, "e": 0.5},
        {"t": "AI", "s": 0.55, "e": 0.9},
        {"t": "Gratis", "s": 0.95, "e": 1.4},
    ]
    ass = captions.build_ass(
        words, 0.0, 2.0, 1080, 1920,
        style=karaoke_st,
        offset_s=0.2,
        highlight_keywords=["gratis"],
    )
    assert "{\\b1\\c" in ass
    assert "\\fscx110\\fscy110" in ass

    sid = db.new_id()
    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", "C:/fake/v.mp4", "Sesi Cap", 10.0, "groq", "llama-3.3-70b-versatile", "offline", "C:/fake/out", now, now),
    )
    conn.execute(
        """INSERT INTO transcripts (session_id, engine, words, segments, created_at)
           VALUES (?,?,?,?,?)""",
        (sid, "faster-whisper:small", json.dumps(words), "[]", now),
    )
    conn.execute(
        """INSERT INTO clips (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, hook_title, caption_style_id, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (cid, sid, 1, 0.0, 2.0, 90, 90, 90, 90, "Belajar AI", "builtin-karaoke-emas", now, now),
    )
    conn.commit()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_vtt = client.get(f"/clips/{cid}/subtitle?fmt=vtt&offset_s=0.1&keywords=ai", headers=h)
    assert r_vtt.status_code == 200 and "<b>AI</b>" in r_vtt.text

    r_pack = client.post(f"/clips/{cid}/social-pack", headers=h)
    assert r_pack.status_code == 200
    pack = r_pack.json()
    assert "youtube_shorts" in pack["platforms"]
    assert "tiktok" in pack["platforms"]
    assert "instagram_reels" in pack["platforms"]
    print("[OK] Karaoke & Pill styles, offset+keywords export, and multi-platform social-pack")


if __name__ == "__main__":
    test_captions_plus()
    db.close_all()
    print("SEMUA TEST CAPTION TAMBAHAN LULUS.")
