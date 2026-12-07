"""Analytics & Earnings Tracker: metrik performa klip/campaign & perbandingan pendapatan vs biaya AI."""
from __future__ import annotations

from typing import Any

import httpx

from autoclipper import ai_provider
import db
from logging_util import redact_secrets


def record_metrics(
    platform: str,
    external_video_id: str = "",
    publishing_job_id: str | None = None,
    views: int = 0,
    likes: int = 0,
    comments: int = 0,
    shares: int = 0,
    estimated_revenue: float = 0.0,
) -> dict[str, Any]:
    plat = (platform or "youtube").lower().strip()
    if plat not in ("youtube", "tiktok", "instagram"):
        raise ValueError("Platform harus youtube, tiktok, atau instagram")
    aid = db.new_id()
    now = db.now()
    db.exec_(
        """INSERT INTO clip_analytics
           (id, publishing_job_id, platform, external_video_id, views, likes, comments, shares, estimated_revenue, fetched_at)
           VALUES (?,?,?,?,?,?,?,?,?,?)""",
        (
            aid,
            publishing_job_id,
            plat,
            external_video_id.strip(),
            max(0, int(views)),
            max(0, int(likes)),
            max(0, int(comments)),
            max(0, int(shares)),
            max(0.0, float(estimated_revenue)),
            now,
        ),
    )
    return db.one("SELECT * FROM clip_analytics WHERE id=?", (aid,)) or {}


def sync_youtube_metrics(video_id: str, access_token: str, publishing_job_id: str | None = None) -> dict[str, Any]:
    """Ambil statistik real-time dari YouTube Data API v3."""
    with httpx.Client(timeout=20) as client:
        r = client.get(
            "https://www.googleapis.com/youtube/v3/videos",
            headers={"Authorization": f"Bearer {access_token}"},
            params={"part": "statistics", "id": video_id},
        )
    if r.status_code != 200:
        raise RuntimeError(f"YouTube Analytics API HTTP {r.status_code}: {redact_secrets(r.text[:200])}")
    items = (r.json() or {}).get("items") or []
    if not items:
        raise KeyError("Video YouTube tidak ditemukan")
    st = items[0].get("statistics") or {}
    return record_metrics(
        platform="youtube",
        external_video_id=video_id,
        publishing_job_id=publishing_job_id,
        views=int(st.get("viewCount") or 0),
        likes=int(st.get("likeCount") or 0),
        comments=int(st.get("commentCount") or 0),
        shares=0,
        estimated_revenue=0.0,
    )


def get_analytics_summary() -> dict[str, Any]:
    totals = db.one(
        """SELECT COUNT(*) AS records,
                  COALESCE(SUM(views), 0) AS views,
                  COALESCE(SUM(likes), 0) AS likes,
                  COALESCE(SUM(comments), 0) AS comments,
                  COALESCE(SUM(shares), 0) AS shares,
                  COALESCE(SUM(estimated_revenue), 0.0) AS estimated_revenue
           FROM clip_analytics"""
    ) or {}
    by_platform = db.all_(
        """SELECT platform, COUNT(*) AS records,
                  COALESCE(SUM(views), 0) AS views,
                  COALESCE(SUM(likes), 0) AS likes,
                  COALESCE(SUM(comments), 0) AS comments,
                  COALESCE(SUM(shares), 0) AS shares,
                  COALESCE(SUM(estimated_revenue), 0.0) AS estimated_revenue
           FROM clip_analytics
           GROUP BY platform
           ORDER BY views DESC"""
    )
    recent = db.all_("SELECT * FROM clip_analytics ORDER BY fetched_at DESC LIMIT 30")
    by_campaign = db.all_(
        """SELECT c.id, c.name, c.status,
                  COUNT(DISTINCT cc.clip_id) AS clips_generated,
                  COALESCE(SUM(ca.views), 0) AS views,
                  COALESCE(SUM(ca.likes), 0) AS likes,
                  COALESCE(SUM(ca.comments), 0) AS comments,
                  COALESCE(SUM(ca.shares), 0) AS shares,
                  COALESCE(SUM(ca.estimated_revenue), 0.0) AS estimated_revenue
           FROM campaigns c
           LEFT JOIN clip_candidates cc ON cc.campaign_id = c.id AND cc.is_duplicate = 0
           LEFT JOIN publishing_jobs pj ON pj.clip_id = cc.clip_id
           LEFT JOIN clip_analytics ca ON ca.publishing_job_id = pj.id
           GROUP BY c.id
           ORDER BY views DESC, c.updated_at DESC"""
    )
    return {"totals": totals, "by_platform": by_platform, "by_campaign": by_campaign, "recent": recent}


def get_earnings_summary() -> dict[str, Any]:
    an = get_analytics_summary()
    ai_use = ai_provider.get_usage_summary(limit=20)
    rev = float((an.get("totals") or {}).get("estimated_revenue") or 0.0)
    cost = float((ai_use.get("totals") or {}).get("estimated_cost_usd") or 0.0)
    return {
        "total_revenue_usd": round(rev, 4),
        "total_ai_cost_usd": round(cost, 4),
        "net_margin_usd": round(rev - cost, 4),
        "by_platform": an["by_platform"],
        "ai_totals": ai_use["totals"],
    }
