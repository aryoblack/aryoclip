"""Unit & integration test untuk fitur Fase 1:
1. Custom / Ollama LLM provider tanpa API key
2. Deteksi hardware encoder (hwaccel) & fallback ke CPU
3. Auto social_caption + export .srt & .ass sinkron multi-segmen
"""
import json
import os
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))

_TMP = Path(tempfile.mkdtemp(prefix="klipku_test_fase1_"))
os.environ["KLIPKU_DATA"] = str(_TMP)
os.environ["KLIPKU_OUTPUT"] = str(_TMP / "output")
os.environ["KLIPKU_TOKEN"] = "test-token"

import captions  # noqa: E402
import config  # noqa: E402
import db  # noqa: E402
import detect  # noqa: E402
import hwaccel  # noqa: E402
import server  # noqa: E402
from proc import Job  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_hwaccel():
    info = hwaccel.detect_encoders()
    assert "preferred" in info and "available" in info
    enc_id, args = hwaccel.encoder_args("cpu")
    assert enc_id == "cpu"
    assert "libx264" in args
    enc_auto, _ = hwaccel.encoder_args("auto")
    assert enc_auto in hwaccel.ENCODERS
    print("[OK] hwaccel:", info["preferred_label"], "| available:", info["available"])


def test_srt_build():
    words = [
        {"t": "Halo", "s": 10.0, "e": 10.4},
        {"t": "dunia", "s": 10.45, "e": 10.9},
        {"t": "ini", "s": 12.0, "e": 12.3},
        {"t": "hook.", "s": 25.0, "e": 25.6},
    ]
    segs = [(24.5, 26.5), (10.0, 13.0)]  # hook 2 dtk di depan, lalu cerita 3 dtk
    srt = captions.build_srt(words, 10.0, 26.5, overrides={"2": "klip"}, segments=segs)
    assert "00:00:00,500 --> 00:00:01,500" in srt, srt
    assert "HOOK." in srt
    assert "HALO DUNIA" in srt and "KLIP" in srt
    print("[OK] build_srt multi-segment & override")


def test_custom_llm_and_routes():
    db.init()
    st = db.get_settings()
    assert st["custom_base_url"] == "http://127.0.0.1:11434/v1"
    assert st["video_encoder"] == "auto"
    assert st["audio_normalize"] is True

    class FakeResp:
        def __init__(self, payload):
            self.status_code = 200
            self._payload = payload
            self.text = json.dumps(payload)
            self.headers = {}

        def json(self):
            return self._payload

    transcript = {
        "words": [
            {"t": "Rahasia", "s": 0.0, "e": 0.5},
            {"t": "sukses", "s": 0.6, "e": 1.1},
            {"t": "itu", "s": 1.2, "e": 1.5},
            {"t": "konsisten", "s": 1.6, "e": 2.2},
            {"t": "setiap", "s": 2.3, "e": 2.8},
            {"t": "hari.", "s": 2.9, "e": 3.5},
        ]
    }
    # Tambah kata agar lolos panjang minimal
    for i in range(6, 40):
        transcript["words"].append({"t": f"kata{i}", "s": float(i), "e": float(i) + 0.5})

    fake_detect_json = json.dumps({
        "clips": [{
            "start": 0, "end": 1, "peak": 0,
            "hook": 88, "flow": 85, "value": 90,
            "title": "Rahasia Konsisten",
            "reason": "Pembukaan kuat",
            "social_caption": "Setuju gak? Tulis di komentar! #tips #sukses #konten"
        }]
    })
    with patch("ai_providers.httpx.post", return_value=FakeResp({"choices": [{"message": {"content": fake_detect_json}}]})):
        res = detect.detect(
            transcript, 45.0, 1, "30-60", "custom", "llama3.1:8b", None, Job(), lambda *a, **kw: None
        )
    assert len(res) == 1
    assert res[0]["social_caption"] == "Setuju gak? Tulis di komentar! #tips #sukses #konten"

    # Test API routes via TestClient
    sid = db.new_id()
    cid = db.new_id()
    db.exec_(
        "INSERT INTO sessions(id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, "
        "clip_count, clip_duration, stage, output_dir, created_at, updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        (sid, "file", "dummy.mp4", "Test", 45.0, "custom", "llama3.1:8b", "offline", 1, "30-60", "done",
         str(_TMP / "output"), db.now(), db.now()),
    )
    db.exec_(
        "INSERT INTO transcripts(session_id, engine, words, segments, created_at) VALUES(?,?,?,?,?)",
        (sid, "faster-whisper:small", json.dumps(transcript["words"]), "[]", db.now()),
    )
    db.exec_(
        "INSERT INTO clips(id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, "
        "hook_title, social_caption, created_at, updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        (cid, sid, 1, 0.0, 30.0, 88, 88, 85, 90, "Rahasia Konsisten", res[0]["social_caption"], db.now(), db.now()),
    )

    client = TestClient(server.app)
    hdr = {"X-Klipku-Token": "test-token"}

    r_st = client.get("/settings", headers=hdr)
    assert r_st.status_code == 200
    assert "hwaccel" in r_st.json()["settings"]

    r_srt = client.get(f"/clips/{cid}/subtitle?fmt=srt", headers=hdr)
    assert r_srt.status_code == 200
    assert "RAHASIA SUKSES ITU" in r_srt.text

    r_ass = client.get(f"/clips/{cid}/subtitle?fmt=ass", headers=hdr)
    assert r_ass.status_code == 200
    assert "[Script Info]" in r_ass.text

    fake_soc = json.dumps({"social_caption": "Caption baru dari AI! #fyp #belajar"})
    with patch("ai_providers.httpx.post", return_value=FakeResp({"choices": [{"message": {"content": fake_soc}}]})):
        r_soc = client.post(f"/clips/{cid}/social-caption", json={}, headers=hdr)
    assert r_soc.status_code == 200
    assert r_soc.json()["social_caption"] == "Caption baru dari AI! #fyp #belajar"
    print("[OK] custom LLM + routes (/settings, /subtitle, /social-caption)")


if __name__ == "__main__":
    test_hwaccel()
    test_srt_build()
    test_custom_llm_and_routes()
    print("SEMUA TEST FASE 1 LULUS.")
