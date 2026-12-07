"""End-to-end & Campaign Audit verification suite for AryoClip AI Auto Clipper."""
from datetime import datetime
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-ac-e2e-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from autoclipper import queue as ac_queue  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def verify_ui_dom_ids():
    """Pastikan seluruh ID DOM yang diakses autoclipper.js & queue.js benar-benar ada di ui/index.html."""
    html = (ROOT / "ui" / "index.html").read_text(encoding="utf-8")
    html_ids = set(re.findall(r'id="([^"]+)"', html))
    for js_name in ("autoclipper.js", "queue.js"):
        js_txt = (ROOT / "ui" / "js" / js_name).read_text(encoding="utf-8")
        used_ids = set(re.findall(r"\$\(\s*'([^']+)'\s*\)", js_txt))
        missing = used_ids - html_ids
        assert not missing, f"Missing DOM IDs in ui/index.html for {js_name}: {missing}"
    print("[OK] UI DOM ID integrity check (autoclipper.js & queue.js <-> index.html)")


def test_e2e_autoclipper():
    config.DATA = DATA_DIR
    db.init()
    styles.seed()

    # 1. Cron evaluator unit tests
    assert ac_queue.cron_matches_now("@hourly", datetime(2026, 12, 3, 14, 0)) is True
    assert ac_queue.cron_matches_now("@hourly", datetime(2026, 12, 3, 14, 15)) is False
    assert ac_queue.cron_matches_now("*/30 * * * *", datetime(2026, 12, 3, 14, 30)) is True
    assert ac_queue.cron_matches_now("15 9 * * *", datetime(2026, 12, 3, 9, 15)) is True
    print("[OK] Campaign cron scheduler expression matcher")

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}
    base = "/api/autoclipper/v1"

    # 2. Campaign validation & local path security
    r_bad_dur = client.post(
        f"{base}/campaigns",
        json={"name": "Invalid Dur", "rules": {"min_duration_s": 50, "max_duration_s": 20}},
        headers=h,
    )
    assert r_bad_dur.status_code == 400

    r_camp = client.post(
        f"{base}/campaigns",
        json={
            "name": "E2E Async Campaign",
            "description": "End-to-end test campaign",
            "status": "active",
            "schedule_cron": "@daily",
            "target_platforms": ["youtube", "tiktok"],
            "output_limit": 1,
            "rules": {
                "min_duration_s": 5,
                "max_duration_s": 30,
                "required_hashtags": ["#aryoclip"],
                "required_mentions": ["@aryocoding"],
                "editing_rules": {"template_id": "ac-tpl-blur"},
                "qc_strict": True,
            },
        },
        headers=h,
    )
    assert r_camp.status_code == 200
    cid = r_camp.json()["campaign"]["id"]

    # Partial update with min > max must be rejected
    assert client.put(f"{base}/campaigns/{cid}", json={"rules": {"min_duration_s": 90}}, headers=h).status_code == 400

    # Non-existent local file source must be rejected
    assert client.post(
        f"{base}/campaigns/{cid}/sources",
        json={"source_type": "file", "source_uri": str(DATA_DIR / "tidak_ada.mp4")},
        headers=h,
    ).status_code in (400, 404)
    print("[OK] Campaign duration & local file security validation")

    # 3. Create real 6s MP4 video + session + transcript, attach as source, and run async campaign (auto_edit + QC)
    src_mp4 = DATA_DIR / "e2e_source.mp4"
    subprocess.run(
        [
            str(config.FFMPEG), "-y",
            "-f", "lavfi", "-i", "color=c=0x0F766E:s=1280x720:r=24:d=6",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=6",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-shortest", str(src_mp4),
        ],
        check=True, capture_output=True,
    )

    sid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions
           (id, source_type, source_path, title, duration_s, width, height, fps, provider, model, transcribe_mode, output_dir, stage, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", str(src_mp4), "E2E Video", 6.0, 1280, 720, 24.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), "done", now, now),
    )
    words = [
        {"t": "Rahasia", "s": 0.2, "e": 0.8, "p": 0.99},
        {"t": "fokus", "s": 0.9, "e": 1.5, "p": 0.99},
        {"t": "pagi", "s": 1.6, "e": 2.2, "p": 0.99},
        {"t": "hari", "s": 2.3, "e": 3.0, "p": 0.99},
    ]
    segs = [{"s": 0.0, "e": 5.8, "text": "Rahasia fokus pagi hari yang mengubah produktivitas."}]
    conn.execute(
        "INSERT INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (sid, "faster-whisper:small", json.dumps(words), json.dumps(segs), now),
    )
    conn.commit()

    r_src = client.post(
        f"{base}/campaigns/{cid}/sources",
        json={"source_type": "file", "session_id": sid, "license_verified": True},
        headers=h,
    )
    assert r_src.status_code == 200

    r_async = client.post(
        f"{base}/campaigns/{cid}/run-async",
        json={"auto_edit": True, "run_qc": True},
        headers=h,
    )
    assert r_async.status_code == 200
    jid = r_async.json()["job"]["id"]

    job = None
    for _ in range(150):
        job = client.get(f"{base}/jobs/{jid}", headers=h).json()["job"]
        if job["status"] in ("completed", "failed", "cancelled"):
            break
        time.sleep(0.3)
    assert job and job["status"] == "completed", f"Async campaign job failed: {job}"

    r_clips = client.get(f"{base}/campaigns/{cid}/clips", headers=h)
    assert r_clips.status_code == 200 and len(r_clips.json()["clips"]) == 1
    rendered_clip = r_clips.json()["clips"][0]
    assert rendered_clip["status"] == "done" and Path(rendered_clip["output_path"]).is_file()
    print("[OK] Async Campaign Queue (Source -> Analyze -> Select -> Metadata -> 9:16 FFmpeg Render -> QC)")

    # 4. Subtitle preview, Auto Clipper Settings & Earnings Entries
    r_sub = client.post(
        f"{base}/clips/{rendered_clip['id']}/subtitle-preview",
        json={"highlight_keywords": ["fokus"]},
        headers=h,
    )
    assert r_sub.status_code == 200 and "[Events]" in r_sub.json()["ass"]

    r_set = client.put(f"{base}/settings", json={"whisper_engine": "groq", "default_rpm_usd": 0.25}, headers=h)
    assert r_set.status_code == 200 and r_set.json()["settings"]["whisper_engine"] == "groq"

    r_ee = client.post(
        f"{base}/earnings/entries",
        json={"campaign_id": cid, "platform": "youtube", "source_type": "affiliate", "amount_usd": 19.50, "note": "Komisi link"},
        headers=h,
    )
    assert r_ee.status_code == 200
    eid = r_ee.json()["entry"]["id"]

    r_esum = client.get(f"{base}/earnings/summary", headers=h)
    assert r_esum.status_code == 200 and r_esum.json()["entries_revenue_usd"] >= 19.50
    assert client.delete(f"{base}/earnings/entries/{eid}", headers=h).status_code == 200
    print("[OK] Subtitle ASS Preview + Auto Clipper Settings + Earnings Entries & Campaign ROI")


if __name__ == "__main__":
    verify_ui_dom_ids()
    test_e2e_autoclipper()
    db.close_all()
    print("SEMUA TEST E2E & AUDIT CAMPAIGN LULUS.")
