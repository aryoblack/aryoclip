"""Unit & integration tests for AI Auto Clipper — Fase 2 (AI Analyzer)."""
import json
import os
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f2-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from autoclipper import ai_analyzer, ai_provider  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def _seed_session_with_transcript() -> str:
    sid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES ('%s', 'file', 'C:/dummy.mp4', 'Podcast Disiplin', 120.0, 'groq', 'llama-3.3-70b-versatile', 'offline', '%s', 'done', '%s', '%s')"""
        % (sid, str(DATA_DIR).replace("\\", "/"), now, now)
    )
    segs = [
        {"s": 0.0, "e": 12.0, "text": "Kenapa 90 persen orang gagal di minggu pertama? Ini rahasianya."},
        {"s": 12.0, "e": 35.0, "text": "Kebiasaan kecil yang dilakukan konsisten setiap pagi mengubah segalanya."},
        {"s": 35.0, "e": 55.0, "text": "Mulai dari lima menit sehari dan jangan pernah putus dua hari berturut-turut."},
    ]
    words = [{"t": "Kenapa", "s": 0.1, "e": 0.5, "p": 0.99}]
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", json.dumps(words), json.dumps(segs), now),
    )
    conn.commit()
    return sid


def test_fase2_ai_analyzer():
    config.DATA = DATA_DIR
    db.init()
    sid = _seed_session_with_transcript()

    # 1. Mock AI JSON response
    class _FakeAI:
        def chat(self, *a, **kw):
            return ai_provider.AIProviderResult(
                text=json.dumps({
                    "summary": "Pembahasan tentang konsistensi kebiasaan kecil.",
                    "topics": ["Disiplin", "Kebiasaan Pagi"],
                    "segments": [
                        {
                            "start_s": 0.0, "end_s": 12.0, "topic": "Hook Kegagalan",
                            "hook_text": "Kenapa 90% orang gagal?", "storytelling_role": "hook",
                            "context_note": "Pembuka menarik perhatian", "transcript_excerpt": "Kenapa 90 persen...",
                            "interesting_score": 91,
                        },
                        {
                            "start_s": 12.0, "end_s": 55.0, "topic": "Solusi 5 Menit",
                            "hook_text": "Mulai dari lima menit sehari", "storytelling_role": "climax",
                            "context_note": "Poin inti aksi nyata", "transcript_excerpt": "Kebiasaan kecil...",
                            "interesting_score": 88,
                        },
                    ],
                }),
                provider="groq", model="llama-3.3-70b-versatile",
                prompt_tokens=100, completion_tokens=80, total_tokens=180, estimated_cost_usd=0.0001,
            )

    res = ai_analyzer.analyze_session(sid, ai_client=_FakeAI())
    assert res["summary"].startswith("Pembahasan")
    assert len(res["topics"]) == 2
    assert len(res["segments"]) == 2
    assert res["segments"][0]["storytelling_role"] == "hook"
    print("[OK] Structured JSON AI Analyzer + DB persistence (ai_analyses & ai_segments)")

    # 2. Local fallback via API (no API key configured)
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}
    r_post = client.post(f"/api/autoclipper/v1/analyze/{sid}", json={}, headers=h)
    assert r_post.status_code == 200
    a2 = r_post.json()["analysis"]
    assert a2["provider"] == "local" and len(a2["segments"]) == 3

    r_get = client.get(f"/api/autoclipper/v1/analyses/{a2['id']}", headers=h)
    assert r_get.status_code == 200 and len(r_get.json()["analysis"]["segments"]) == 3

    r_list = client.get(f"/api/autoclipper/v1/sessions/{sid}/analyses", headers=h)
    assert r_list.status_code == 200 and len(r_list.json()["analyses"]) == 2
    print("[OK] Local fallback + /analyze, /analyses/{id}, /sessions/{id}/analyses")


if __name__ == "__main__":
    test_fase2_ai_analyzer()
    db.close_all()
    print("SEMUA TEST FASE 2 AUTO CLIPPER LULUS.")
