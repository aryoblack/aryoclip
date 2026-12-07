"""Integration tests for AI Auto Clipper — Fase 8 (Analytics & Earnings Tracker)."""
import os
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-f8-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from autoclipper import ai_provider, analytics  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_fase8_analytics_and_earnings():
    config.DATA = DATA_DIR
    db.init()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # Log AI usage cost
    ai_provider.log_ai_usage("openai", "gpt-4o-mini", "analyze_transcript", 2000, 1000, 0.005)

    # Record platform metrics
    r1 = client.post(
        "/api/autoclipper/v1/analytics/record",
        json={"platform": "youtube", "external_video_id": "yt123", "views": 12500, "likes": 850, "comments": 42, "shares": 15, "estimated_revenue": 14.50},
        headers=h,
    )
    assert r1.status_code == 200
    r2 = client.post(
        "/api/autoclipper/v1/analytics/record",
        json={"platform": "tiktok", "external_video_id": "tt456", "views": 32000, "likes": 2400, "comments": 110, "shares": 95, "estimated_revenue": 8.25},
        headers=h,
    )
    assert r2.status_code == 200

    # Mock YouTube Data API v3 sync
    class _FakeResp:
        status_code = 200
        text = ""
        def json(self):
            return {"items": [{"statistics": {"viewCount": "5000", "likeCount": "300", "commentCount": "12"}}]}

    class _FakeClient:
        def __init__(self, *a, **kw): pass
        def __enter__(self): return self
        def __exit__(self, *a): pass
        def get(self, url, **kw): return _FakeResp()

    with patch.object(analytics.httpx, "Client", _FakeClient):
        rec = analytics.sync_youtube_metrics("yt_sync_1", "tok")
        assert rec["views"] == 5000 and rec["likes"] == 300

    ra = client.get("/api/autoclipper/v1/analytics/summary", headers=h)
    assert ra.status_code == 200
    tot = ra.json()["totals"]
    assert tot["views"] == 49500 and tot["likes"] == 3550

    re = client.get("/api/autoclipper/v1/earnings/summary", headers=h)
    assert re.status_code == 200
    earn = re.json()
    assert abs(earn["total_revenue_usd"] - 22.75) < 0.001
    assert abs(earn["total_ai_cost_usd"] - 0.005) < 0.0001
    assert abs(earn["net_margin_usd"] - 22.745) < 0.001
    print("[OK] Analytics Summary + YouTube API Sync + Earnings vs AI Cost")


if __name__ == "__main__":
    test_fase8_analytics_and_earnings()
    db.close_all()
    print("SEMUA TEST FASE 8 AUTO CLIPPER LULUS.")
