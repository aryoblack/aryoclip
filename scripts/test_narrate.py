"""Tests for Auto-Narasi Video Hening (keyframe extraction, TTS, timed words, and render)."""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-nar-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import narrator  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def _make_silent_video(out_mp4: Path):
    cmd = [
        str(config.FFMPEG),
        "-y",
        "-f", "lavfi",
        "-i", "testsrc2=size=640x360:rate=25:duration=3",
        "-c:v", "libx264",
        "-pix_fmt", "yuv420p",
        str(out_mp4),
    ]
    subprocess.run(cmd, check=True, capture_output=True)


def test_silent_video_narration():
    config.DATA = DATA_DIR
    db.init()
    styles.seed()

    silent_mp4 = DATA_DIR / "silent_desktop.mp4"
    _make_silent_video(silent_mp4)

    frames = narrator.extract_keyframes(silent_mp4, count=2)
    assert len(frames) == 2

    words = narrator.build_timed_words("Halo ini adalah demo rekaman desktop otomatis.", 3.5)
    assert len(words) == 7 and words[-1]["e"] <= 3.5

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_v = client.get("/narrate/voices", headers=h)
    assert r_v.status_code == 200 and len(r_v.json()["voices"]) >= 1
    first_voice = r_v.json()["voices"][0]["id"]

    r_samp = client.post(
        "/narrate/sample",
        json={"language": "id", "voice": first_voice},
        headers=h,
    )
    assert r_samp.status_code == 200
    r_au = client.get(r_samp.json()["audio_url"], headers=h)
    assert r_au.status_code == 200 and len(r_au.content) > 500

    r_scr = client.post(
        "/narrate/script",
        json={"file_path": str(silent_mp4), "topic": "Demo aplikasi AryoClip", "language": "id"},
        headers=h,
    )
    assert r_scr.status_code == 200
    script = r_scr.json()["script"]
    assert len(script) > 10 and r_scr.json()["frames_used"] >= 2

    r_ren = client.post(
        "/narrate/render",
        json={
            "file_path": str(silent_mp4),
            "script": "Ini adalah demo otomatis video hening dengan suara dan subtitle.",
            "language": "id",
            "aspect": "9:16",
            "style_id": "builtin-karaoke-emas",
        },
        headers=h,
    )
    assert r_ren.status_code == 200, r_ren.text
    d = r_ren.json()
    out_mp4 = Path(d["output_path"])
    assert out_mp4.is_file() and out_mp4.stat().st_size > 10000

    # Verify audio stream exists in output MP4
    probe = subprocess.run(
        [str(config.FFPROBE), "-v", "error", "-select_streams", "a", "-show_entries", "stream=codec_type", "-of", "csv=p=0", str(out_mp4)],
        capture_output=True, text=True, check=True,
    )
    assert "audio" in probe.stdout

    r_vid = client.get(d["video_url"], headers=h)
    assert r_vid.status_code == 200
    r_srt = client.get(d["srt_url"], headers=h)
    assert r_srt.status_code == 200 and "-->" in r_srt.text

    # Test upload suara sendiri (audio_path)
    custom_wav = DATA_DIR / "custom_voice.wav"
    subprocess.run(
        [str(config.FFMPEG), "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", str(custom_wav)],
        check=True, capture_output=True,
    )
    r_custom = client.post(
        "/narrate/render",
        json={
            "file_path": str(silent_mp4),
            "audio_path": str(custom_wav),
            "script": "Suara rekaman sendiri untuk demo.",
            "language": "id",
            "aspect": "16:9",
        },
        headers=h,
    )
    assert r_custom.status_code == 200, r_custom.text
    assert Path(r_custom.json()["output_path"]).is_file()

    print("[OK] Keyframes, AI script, TTS synthesis, custom audio upload, timed words, and narrated MP4+SRT render")


if __name__ == "__main__":
    test_silent_video_narration()
    db.close_all()
    print("SEMUA TEST NARASI VIDEO HENING LULUS.")
