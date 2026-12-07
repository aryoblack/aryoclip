"""Earnings Tracker: pencatatan pendapatan manual/affiliate/ads, kalkulator RPM & ROI per campaign."""
from __future__ import annotations

from typing import Any

from autoclipper import ai_provider, analytics
import db

_VALID_PLATFORMS = {"youtube", "tiktok", "instagram", "other"}
_VALID_SOURCES = {"ad_revenue", "affiliate", "sponsorship", "bonus", "other"}


def add_earning_entry(data: dict[str, Any]) -> dict[str, Any]:
    plat = str(data.get("platform") or "youtube").lower().strip()
    if plat not in _VALID_PLATFORMS:
        plat = "other"
    stype = str(data.get("source_type") or "ad_revenue").lower().strip()
    if stype not in _VALID_SOURCES:
        stype = "other"
    amt = float(data.get("amount_usd") or 0.0)
    if amt < 0:
        raise ValueError("Jumlah pendapatan tidak boleh negatif")

    eid = db.new_id()
    now = db.now()
    earned_at = str(data.get("earned_at") or "").strip() or now
    db.exec_(
        """INSERT INTO earnings_entries
           (id, campaign_id, clip_id, platform, source_type, amount_usd, note, earned_at, created_at)
           VALUES (?,?,?,?,?,?,?,?,?)""",
        (
            eid,
            data.get("campaign_id") or None,
            data.get("clip_id") or None,
            plat,
            stype,
            round(amt, 4),
            str(data.get("note") or "").strip()[:240],
            earned_at,
            now,
        ),
    )
    return db.one("SELECT * FROM earnings_entries WHERE id=?", (eid,)) or {}


def list_earning_entries(limit: int = 50) -> list[dict[str, Any]]:
    return db.all_(
        """SELECT ee.*, c.name AS campaign_name
           FROM earnings_entries ee
           LEFT JOIN campaigns c ON c.id = ee.campaign_id
           ORDER BY ee.earned_at DESC, ee.created_at DESC
           LIMIT ?""",
        (max(1, min(200, int(limit))),),
    )


def delete_earning_entry(entry_id: str) -> None:
    if not db.one("SELECT 1 FROM earnings_entries WHERE id=?", (entry_id,)):
        raise KeyError("Catatan pendapatan tidak ditemukan")
    db.exec_("DELETE FROM earnings_entries WHERE id=?", (entry_id,))


def get_full_earnings_report() -> dict[str, Any]:
    an = analytics.get_analytics_summary()
    ai_use = ai_provider.get_usage_summary(limit=20)
    analytics_rev = float((an.get("totals") or {}).get("estimated_revenue") or 0.0)

    manual_row = db.one("SELECT COALESCE(SUM(amount_usd), 0.0) AS s FROM earnings_entries") or {}
    manual_rev = float(manual_row.get("s") or 0.0)

    total_rev = round(analytics_rev + manual_rev, 4)
    ai_cost = round(float((ai_use.get("totals") or {}).get("estimated_cost_usd") or 0.0), 4)
    net_margin = round(total_rev - ai_cost, 4)

    by_source = db.all_(
        """SELECT source_type, COUNT(*) AS entries, COALESCE(SUM(amount_usd), 0.0) AS amount_usd
           FROM earnings_entries
           GROUP BY source_type
           ORDER BY amount_usd DESC"""
    )

    by_campaign = db.all_(
        """SELECT c.id, c.name,
                  COALESCE((SELECT SUM(ee.amount_usd) FROM earnings_entries ee WHERE ee.campaign_id = c.id), 0.0) AS direct_revenue_usd,
                  COALESCE((SELECT SUM(ul.estimated_cost_usd) FROM ai_usage_logs ul
                            JOIN ai_analyses aa ON aa.session_id = ul.session_id
                            WHERE aa.campaign_id = c.id), 0.0) AS ai_cost_usd
           FROM campaigns c
           ORDER BY direct_revenue_usd DESC, c.updated_at DESC"""
    )
    for row in by_campaign:
        row["roi_net_usd"] = round(float(row["direct_revenue_usd"]) - float(row["ai_cost_usd"]), 4)

    return {
        "total_revenue_usd": total_rev,
        "analytics_revenue_usd": round(analytics_rev, 4),
        "entries_revenue_usd": round(manual_rev, 4),
        "total_ai_cost_usd": ai_cost,
        "net_margin_usd": net_margin,
        "by_platform": an["by_platform"],
        "by_source": by_source,
        "by_campaign": by_campaign,
        "entries": list_earning_entries(limit=30),
        "ai_totals": ai_use["totals"],
    }
