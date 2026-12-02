"""Phase 6 feature tests: OpenAI provider, VTT + offset + keywords, social presets, silence trim, project management."""
import json
import os
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))
os.environ["ARYOCLIP_DATA"] = tempfile.mkdtemp(prefix="aryoclip-f6-")

import ai_providers  # noqa: E402
import captions  # noqa: E402
import config  # noqa: E402
import db  # noqa: E402
import render  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_openai_provider():
    assert "openai" in config.PROVIDERS
    prov = ai_providers.get_provider("openai")
    assert prov.spec.id == "openai"
    assert prov.spec.window_words == 5500
    assert "gpt-4o-mini" in prov.spec.default_models
    print("[OK] OpenAI provider configured")


def test_vtt_offset_and_keywords():
    words = [
        {"t": "Halo", "s": 1.0, "e": 1.3},
        {"t": "dunia", "s": 1.35, "e": 1.7},
        {"t": "AI", "s": 1.75, "e": 2.1},
    ]
    vtt = captions.build_vtt(
        words,
        1.0,
        2.5,
        offset_s=0.5,
        highlight_keywords=["ai"],
    )
    assert vtt.startswith("WEBVTT\n\n")
    assert "00:00:00.500 --> 00:00:02.000" in vtt
    assert "<b>AI</b>" in vtt
    srt = captions.build_srt(words, 1.0, 2.5, offset_s=0.25, highlight_keywords=["dunia"])
    assert "00:00:00,250 -->" in srt
    assert "<b>DUNIA</b>" in srt
    print("[OK] WebVTT export + offset_s + highlight_keywords")


def test_social_presets_and_silence_trim():
    tt = render.resolve_social_preset("tiktok")
    assert (tt["width"], tt["height"]) == (1080, 1920)
    assert tt["aspect"] == "9:16"
    yt = render.resolve_social_preset("youtube")
    assert (yt["width"], yt["height"]) == (1920, 1080)
    custom = render.resolve_social_preset("custom", custom_w=1081, custom_h=1351)
    assert custom["width"] % 2 == 0 and custom["height"] % 2 == 0
    assert custom["format"] == "face916"

    trimmed = render.trim_silence_segments([(0.0, 10.0)], [(3.0, 5.0)], pad_s=0.2)
    assert len(trimmed) == 2
    assert round(trimmed[0][1], 2) == 3.2
    assert round(trimmed[1][0], 2) == 4.8
    print("[OK] Social presets + silence trim with padding")


def test_endpoints():
    db.init()
    sid = db.new_id()
    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", "C:/fake/video.mp4", "Proyek Lama", 30.0, "openai", "gpt-4o-mini", "offline", "C:/fake/out", now, now),
    )
    conn.execute(
        """INSERT INTO transcripts (session_id, engine, words, segments, created_at)
           VALUES (?,?,?,?,?)""",
        (sid, "faster-whisper:small", json.dumps([{"t": "Tes", "s": 0.5, "e": 1.0}]), "[]", now),
    )
    conn.execute(
        """INSERT INTO clips (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, hook_title, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
        (cid, sid, 1, 0.0, 5.0, 90, 90, 90, 90, "Judul Tes", now, now),
    )
    conn.commit()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_sub = client.get(f"/clips/{cid}/subtitle?fmt=vtt&offset_s=0.1", headers=h)
    assert r_sub.status_code == 200
    assert "WEBVTT" in r_sub.text

    r_presets = client.get("/presets/social", headers=h)
    assert r_presets.status_code == 200
    assert any(p["id"] == "tiktok" for p in r_presets.json()["presets"])

    r_ren = client.patch(f"/sessions/{sid}", json={"title": "Proyek Baru"}, headers=h)
    assert r_ren.status_code == 200 and r_ren.json()["title"] == "Proyek Baru"

    r_exp = client.get(f"/sessions/{sid}/exports", headers=h)
    assert r_exp.status_code == 200 and r_exp.json()["exports"] == []
    print("[OK] Phase 6 endpoints (/subtitle?fmt=vtt, /presets/social, PATCH /sessions, /exports)")


if __name__ == "__main__":
    test_openai_provider()
    test_vtt_offset_and_keywords()
    test_social_presets_and_silence_trim()
    test_endpoints()
    db.close_all()
    print("SEMUA TEST FASE 6 LULUS.")
