"""Tests for Extract Suara dari Video (/audio/extract & /audio/download)."""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-aud-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def _make_av_video(out_mp4: Path):
    cmd = [
        str(config.FFMPEG),
        "-y",
        "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=2",
        "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
        "-c:v", "libx264", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-shortest",
        str(out_mp4),
    ]
    subprocess.run(cmd, check=True, capture_output=True)


def test_audio_extract():
    config.DATA = DATA_DIR
    db.init()
    src = DATA_DIR / "video_demo.mp4"
    _make_av_video(src)

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_mp3 = client.post(
        "/audio/extract",
        json={"file_path": str(src), "fmt": "mp3", "bitrate": "192k", "denoise": True},
        headers=h,
    )
    assert r_mp3.status_code == 200, r_mp3.text
    d1 = r_mp3.json()
    assert d1["filename"].endswith(".mp3") and d1["size_bytes"] > 1000
    r_dl1 = client.get(d1["download_url"], headers=h)
    assert r_dl1.status_code == 200 and len(r_dl1.content) == d1["size_bytes"]

    r_wav = client.post(
        "/audio/extract",
        json={"file_path": str(src), "fmt": "wav", "denoise": False},
        headers=h,
    )
    assert r_wav.status_code == 200, r_wav.text
    d2 = r_wav.json()
    r_dl2 = client.get(d2["download_url"], headers=h)
    assert r_dl2.status_code == 200 and r_dl2.content[:4] == b"RIFF"

    # Test YouTube URL extraction (mocked _download_youtube_audio)
    from routers import audio as audio_router
    orig_dl = audio_router._download_youtube_audio
    audio_router._download_youtube_audio = lambda url, wd: (src, "Podcast Viral Demo")
    try:
        r_yt = client.post(
            "/audio/extract",
            json={"url": "https://www.youtube.com/watch?v=demo123", "fmt": "mp3"},
            headers=h,
        )
        assert r_yt.status_code == 200, r_yt.text
        d3 = r_yt.json()
        assert d3["filename"].startswith("Podcast_Viral_Demo_") and d3["filename"].endswith(".mp3")
        r_dl3 = client.get(d3["download_url"], headers=h)
        assert r_dl3.status_code == 200 and len(r_dl3.content) == d3["size_bytes"]
    finally:
        audio_router._download_youtube_audio = orig_dl

    print("[OK] Audio extraction MP3 (with denoise) + WAV + YouTube URL + download")


def test_audio_transcribe():
    from unittest.mock import patch

    config.DATA = DATA_DIR
    db.init()
    src = DATA_DIR / "video_demo.mp4"
    if not src.exists():
        _make_av_video(src)

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_ext = client.post(
        "/audio/extract",
        json={"file_path": str(src), "fmt": "mp3", "denoise": False},
        headers=h,
    )
    assert r_ext.status_code == 200, r_ext.text
    audio_path = r_ext.json()["output_path"]

    # Missing Groq key when mode=online -> 400 with helpful error
    with patch("keys.get", return_value=""):
        r_nokey = client.post(
            "/audio/transcribe",
            json={"file_path": audio_path, "mode": "online"},
            headers=h,
        )
        assert r_nokey.status_code == 400, r_nokey.text

    fake_tr = {
        "engine": "groq:whisper-large-v3-turbo",
        "language": "id",
        "segments": [
            {"s": 0.0, "e": 1.2, "text": "Tes audio ke teks."},
            {"s": 1.2, "e": 2.0, "text": "Berhasil disalin."},
        ],
        "words": [{"t": "Tes", "s": 0.0, "e": 0.3}],
    }
    with patch("keys.get", return_value="dummy-groq-key"), \
         patch("transcribe.transcribe_online", return_value=fake_tr):
        r_tr = client.post(
            "/audio/transcribe",
            json={"file_path": audio_path, "language": "id", "mode": "online"},
            headers=h,
        )
        assert r_tr.status_code == 200, r_tr.text
        data = r_tr.json()
        assert data["text"] == "Tes audio ke teks.\nBerhasil disalin."
        assert data["text_with_timestamps"] == "[00:00] Tes audio ke teks.\n[00:01] Berhasil disalin."
        assert data["language"] == "id"
        assert data["engine"] == "groq:whisper-large-v3-turbo"
        assert data["duration_s"] > 0

    print("[OK] Audio to text (/audio/transcribe) online + error handling")


if __name__ == "__main__":
    test_audio_extract()
    test_audio_transcribe()
    db.close_all()
    print("SEMUA TEST EXTRACT AUDIO LULUS.")
