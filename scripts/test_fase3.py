"""Test Fase 3:
1. Smooth panning keyframes + active speaker scoring di tracking.py & crop expression di render.py
2. Batch queue endpoint POST /sessions/batch & /active queued_count
"""
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))

_TMP = Path(tempfile.mkdtemp(prefix="klipku_test_fase3_"))
os.environ.setdefault("KLIPKU_ENGINE", str(ROOT / "engine"))
os.environ["KLIPKU_DATA"] = str(_TMP)
os.environ["KLIPKU_OUTPUT"] = str(_TMP / "output")
os.environ["KLIPKU_TOKEN"] = "test-token"

import db  # noqa: E402
import render  # noqa: E402
import server  # noqa: E402
import tracking  # noqa: E402
from config import FFMPEG  # noqa: E402
from proc import Job, probe  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_smooth_panning_and_render():
    # Simulasikan subjek bergerak dari kiri (0.25) ke kanan (0.75) dalam 4 detik
    ss = []
    for k in range(32):
        t = k * 0.125
        cx = 0.25 + 0.50 * (k / 31.0)
        ss.append((t, [{"cx": cx, "cy": 0.4, "w": 0.12, "h": 0.18, "sc": 0.9}], None))
    tr = tracking._tracks(ss, 0.0, 4.0)
    assert len(tr) == 1
    assert "pan" in tr[0] and len(tr[0]["pan"]) >= 3
    analysis = {"shots": [{"s": 0.0, "e": 4.0, "tracks": tr}], "facecam": None}
    segs = tracking.layout_segments(analysis, 9 / 16, 1280, 720, allow_dual=True)
    assert len(segs) == 1 and "pan" in segs[0]

    graph, _ = render.video_graph("face916", 1280, 720, 720, 1280, analysis=analysis)
    assert "if(lt(t," in graph, graph

    # Render nyata dengan FFmpeg untuk memastikan ekspresi crop valid
    src = _TMP / "pan_src.mp4"
    out = _TMP / "pan_out.mp4"
    work = _TMP / "work"
    work.mkdir(exist_ok=True)
    subprocess.run([
        str(FFMPEG), "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "color=c=green:s=1280x720:d=3",
        "-f", "lavfi", "-i", "sine=frequency=440:duration=3",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", str(src),
    ], check=True)
    clip = {
        "id": "c_pan", "format": "face916", "resolution": "720p",
        "start_s": 0.0, "end_s": 2.5, "subtitle_on": 0, "title_overlay": 0,
        "hook_title": "Pan", "caption_overrides": "{}", "gaming_crop": "{}",
    }
    render.render_clip(src, 1280, 720, clip, [], out, work, Job(), analysis=analysis, watermark={"mode": "off"})
    assert out.is_file() and probe(out)["width"] == 720
    print("[OK] smooth panning + FFmpeg crop expression render")


def test_batch_queue():
    db.init()
    client = TestClient(server.app)
    hdr = {"X-Klipku-Token": "test-token"}
    with patch("server.pipeline.create_session", side_effect=lambda p: {"id": p["url"], **p}) as mock_cs:
        r = client.post("/sessions/batch", json={
            "urls": ["https://youtu.be/aaa", "https://youtu.be/bbb", "https://youtu.be/ccc"],
            "format": "face916", "resolution": "1080p",
        }, headers=hdr)
        assert r.status_code == 200, r.text
        data = r.json()
        assert data["count"] == 3 and len(data["sessions"]) == 3
        assert mock_cs.call_count == 3
    print("[OK] POST /sessions/batch")


if __name__ == "__main__":
    test_smooth_panning_and_render()
    test_batch_queue()
    print("SEMUA TEST FASE 3 LULUS.")
