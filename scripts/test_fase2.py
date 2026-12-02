"""Test Fase 2:
1. Animasi caption ASS ('pop' & 'bounce') + StyleIn validation
2. Upload/konversi BGM + render FFmpeg dengan sidechaincompress auto-ducking
"""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))

_TMP = Path(tempfile.mkdtemp(prefix="klipku_test_fase2_"))
os.environ.setdefault("KLIPKU_ENGINE", str(ROOT / "engine"))
os.environ["KLIPKU_DATA"] = str(_TMP)
os.environ["KLIPKU_OUTPUT"] = str(_TMP / "output")
os.environ["KLIPKU_TOKEN"] = "test-token"

import captions  # noqa: E402
import db  # noqa: E402
import render  # noqa: E402
import server  # noqa: E402
from config import FFMPEG  # noqa: E402
from proc import Job, probe  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_caption_animations():
    words = [{"t": "Mantap", "s": 0.2, "e": 0.8}, {"t": "sekali", "s": 0.85, "e": 1.4}]
    ass_pop = captions.build_ass(words, 0.0, 2.0, 1080, 1920, style={"animation": "pop"})
    assert "\\fscx116\\fscy116\\t(0,80,\\fscx100\\fscy100)" in ass_pop
    ass_bounce = captions.build_ass(words, 0.0, 2.0, 1080, 1920, style={"animation": "bounce"})
    assert "\\fscx85\\fscy85\\t(0,60,\\fscx114\\fscy114)\\t(60,130,\\fscx100\\fscy100)" in ass_bounce
    print("[OK] ASS pop & bounce animations")


def test_bgm_and_render():
    db.init()
    client = TestClient(server.app)
    hdr = {"X-Klipku-Token": "test-token"}

    # Buat video sumber sintetis 3 detik (dengan suara 440Hz) dan BGM 2 detik (880Hz)
    src = _TMP / "src.mp4"
    bgm_src = _TMP / "bgm.wav"
    subprocess.run([
        str(FFMPEG), "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "color=c=blue:s=640x360:d=3",
        "-f", "lavfi", "-i", "sine=frequency=440:duration=3",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", str(src),
    ], check=True)
    subprocess.run([
        str(FFMPEG), "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "sine=frequency=880:duration=2", str(bgm_src),
    ], check=True)

    r_up = client.put("/settings/bgm-audio", json={"path": str(bgm_src)}, headers=hdr)
    assert r_up.status_code == 200, r_up.text
    assert (_TMP / "bgm.mp3").is_file()

    r_set = client.put("/settings", json={"bgm": {"enabled": True, "volume": 0.2, "ducking": True}}, headers=hdr)
    assert r_set.status_code == 200, r_set.text

    # Buat preset custom dengan animasi bounce
    r_st = client.post("/caption-styles", json={
        "name": "Bounce Test", "font_family": "Poppins ExtraBold", "font_size": 84,
        "color": "#FFFFFF", "highlight_color": "#FFD400", "animation": "bounce",
    }, headers=hdr)
    assert r_st.status_code == 200, r_st.text
    style = r_st.json()

    out_mp4 = _TMP / "out_bgm.mp4"
    work = _TMP / "work"
    work.mkdir(exist_ok=True)
    clip = {
        "id": "c1", "format": "face916", "resolution": "720p",
        "start_s": 0.0, "end_s": 2.5, "subtitle_on": 1, "title_overlay": 0,
        "hook_title": "Test BGM", "caption_overrides": "{}", "gaming_crop": "{}",
    }
    words = [{"t": "Tes", "s": 0.2, "e": 0.7}, {"t": "audio", "s": 0.8, "e": 1.4}]
    render.render_clip(src, 640, 360, clip, words, out_mp4, work, Job(), style=style, watermark={"mode": "off"})
    assert out_mp4.is_file() and out_mp4.stat().st_size > 1000
    info = probe(out_mp4)
    assert info["width"] == 720 and info["height"] == 1280
    print("[OK] BGM sidechaincompress + bounce caption render:", out_mp4.stat().st_size, "bytes")


if __name__ == "__main__":
    test_caption_animations()
    test_bgm_and_render()
    print("SEMUA TEST FASE 2 LULUS.")
