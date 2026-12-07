"""Unit & integration tests for AI Auto Clipper — Fase 1 (AI Provider Abstraction & Token/Cost Monitoring)."""
import os
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f1-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import ai_providers  # noqa: E402
import config  # noqa: E402
import db  # noqa: E402
import keys  # noqa: E402
import server  # noqa: E402
from autoclipper import ai_provider  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase1_ai_provider():
    config.DATA = DATA_DIR
    db.init()

    # 1. Verify non-destructive DB migration created all 14 autoclipper tables
    c = db.conn()
    tables = {r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
    expected_tables = {
        "campaigns", "campaign_rules", "campaign_sources",
        "ai_analyses", "ai_segments", "clip_candidates", "ai_scoring",
        "clip_metadata", "clip_templates", "publishing_accounts",
        "publishing_jobs", "publishing_logs", "clip_analytics", "ai_usage_logs",
    }
    missing = expected_tables - tables
    assert not missing, f"Missing autoclipper tables: {missing}"
    # Existing tables must still be intact
    assert {"sessions", "clips", "quote_projects"}.issubset(tables)
    print("[OK] Non-destructive SQLite migration (14 tables + existing tables intact)")

    # 2. Cost estimation unit check
    assert ai_provider.estimate_cost_usd("custom", "llama3.1:8b", 1000, 500) == 0.0
    assert ai_provider.estimate_cost_usd("openai", "gpt-4o-mini", 1000, 1000) > 0.0
    assert ai_provider.estimate_whisper_cost_usd(60.0) == 0.006
    print("[OK] Cost estimation logic")

    # 3. Retry on transient error + AuthError immediate raise + usage logging
    prev_web = keys.WEB
    keys.WEB = True
    keys._web_keys["openai"] = "test-openai-key"
    try:
        calls = {"n": 0}

        class _FlakyProvider:
            def chat(self, model, key, system, user, job, json_mode=True):
                calls["n"] += 1
                if calls["n"] == 1:
                    raise RuntimeError("temporary network glitch")
                return '{"ok": true}'

        with patch.object(ai_providers, "get_provider", return_value=_FlakyProvider()):
            ac = ai_provider.AutoClipperAIProvider()
            res = ac.chat("sys", "hello world test", operation="unit_test", provider_id="openai", model="gpt-4o-mini", max_retries=2, backoff_base_s=0.01)
            assert calls["n"] == 2
            assert res.text == '{"ok": true}'
            assert res.total_tokens > 0 and res.estimated_cost_usd > 0

        class _AuthFailProvider:
            def chat(self, model, key, system, user, job, json_mode=True):
                raise ai_providers.AuthError("invalid key")

        with patch.object(ai_providers, "get_provider", return_value=_AuthFailProvider()):
            raised = False
            try:
                ac.chat("sys", "hello", provider_id="openai", model="gpt-4o-mini", max_retries=2, backoff_base_s=0.01)
            except ai_providers.AuthError:
                raised = True
            assert raised, "AuthError must not be swallowed or retried"

        # 4. OpenAI Whisper API mock transcription
        wav = DATA_DIR / "sample.wav"
        wav.write_bytes(b"RIFF0000WAVEfmt ")

        class _FakeResp:
            status_code = 200
            text = ""
            def json(self):
                return {
                    "duration": 12.0,
                    "words": [{"word": "Halo", "start": 0.1, "end": 0.5}],
                    "segments": [{"start": 0.1, "end": 0.5, "text": "Halo"}],
                }

        class _FakeClient:
            def __init__(self, *a, **kw): pass
            def __enter__(self): return self
            def __exit__(self, *a): pass
            def post(self, url, **kw):
                return _FakeResp()

        with patch.object(ai_provider.httpx, "Client", _FakeClient):
            tr = ac.transcribe_whisper_api(wav, language="id")
            assert tr["engine"] == "openai:whisper-1"
            assert len(tr["words"]) == 1 and tr["words"][0]["t"] == "Halo"
    finally:
        keys._web_keys.pop("openai", None)
        keys.WEB = prev_web
    print("[OK] Retry, AuthError guard, Whisper API & ai_usage_logs")

    # 5. API Endpoints /api/autoclipper/v1/ai/*
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}
    rp = client.get("/api/autoclipper/v1/ai/providers", headers=h)
    assert rp.status_code == 200 and "openai" in rp.json()["providers"]
    ru = client.get("/api/autoclipper/v1/ai/usage", headers=h)
    assert ru.status_code == 200 and ru.json()["totals"]["calls"] >= 2
    print("[OK] /api/autoclipper/v1/ai/providers & /usage endpoints")


if __name__ == "__main__":
    test_fase1_ai_provider()
    db.close_all()
    print("SEMUA TEST FASE 1 AUTO CLIPPER LULUS.")
