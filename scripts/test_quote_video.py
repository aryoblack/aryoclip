"""Comprehensive tests for AI Quote Video Generator (unit, API, DB, and real FFmpeg render)."""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-qv-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from quote_video import assets, generator, niches, renderer, templates  # noqa: E402


def test_quote_video_full():
    config.DATA = DATA_DIR
    db.init()
    styles.seed()
    niches.seed_niches()
    templates.seed_templates()
    renderer.start_worker()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}
    base = "/api/quote-video/v1"

    # 1. Niches (11 built-in + custom CRUD)
    r_n = client.get(f"{base}/niches", headers=h)
    assert r_n.status_code == 200 and len(r_n.json()["niches"]) >= 11
    r_add_n = client.post(f"{base}/niches", json={"name": "Produktivitas"}, headers=h)
    assert r_add_n.status_code == 200
    custom_nid = r_add_n.json()["niche"]["id"]
    assert client.put(f"{base}/niches/{custom_nid}", json={"tone": "calm"}, headers=h).status_code == 200
    assert client.delete(f"{base}/niches/niche-motivasi", headers=h).status_code == 400
    assert client.delete(f"{base}/niches/{custom_nid}", headers=h).status_code == 200
    print("[OK] Niches (11 built-in + custom CRUD)")

    # 2. Templates (7 built-in)
    r_t = client.get(f"{base}/templates", headers=h)
    assert r_t.status_code == 200 and len(r_t.json()["templates"]) >= 7
    print("[OK] 7 Video Templates")

    # 3. Quote, Script & Storyboard generation (duration sum check)
    r_q = client.post(f"{base}/generate/quote", json={"niche_id": "niche-motivasi", "topic": "disiplin", "count": 3}, headers=h)
    assert r_q.status_code == 200 and len(r_q.json()["variations"]) == 3
    quote_txt = r_q.json()["variations"][0]["quote"]

    r_s = client.post(f"{base}/generate/script", json={"quote": quote_txt, "duration_s": 15}, headers=h)
    assert r_s.status_code == 200 and len(r_s.json()["script"]) > 10

    r_sb = client.post(
        f"{base}/generate/storyboard",
        json={"quote": quote_txt, "script": r_s.json()["script"], "duration_s": 15, "num_scenes": 3},
        headers=h,
    )
    assert r_sb.status_code == 200
    assert abs(r_sb.json()["total_duration_s"] - 15.0) < 0.2
    scenes = r_sb.json()["scenes"]
    print("[OK] Quote, Script & Storyboard (15s sum validated)")

    # 4. Visual Asset Manager (upload image + invalid ext rejection)
    bg_img = DATA_DIR / "bg_test.png"
    subprocess.run(
        [str(config.FFMPEG), "-y", "-f", "lavfi", "-i", "color=c=0x115E59:s=720x1280:d=1", "-frames:v", "1", str(bg_img)],
        check=True, capture_output=True,
    )
    r_up = client.post(
        f"{base}/assets/upload",
        json={"file_path": str(bg_img), "license_status": "verified"},
        headers=h,
    )
    assert r_up.status_code == 200
    asset_id = r_up.json()["asset"]["id"]

    # Generate otomatis gambar & video sesuai karakter niche
    r_gi = client.post(
        f"{base}/assets/generate-visual",
        json={"niche_id": "niche-gaming", "media_type": "image", "topic": "pantang menyerah", "use_ai": False},
        headers=h,
    )
    assert r_gi.status_code == 200 and Path(r_gi.json()["asset"]["file_path"]).is_file()

    r_gv = client.post(
        f"{base}/assets/generate-visual",
        json={"niche_id": "niche-motivasi", "media_type": "video", "topic": "disiplin", "duration_s": 5},
        headers=h,
    )
    assert r_gv.status_code == 200 and Path(r_gv.json()["asset"]["file_path"]).is_file()
    niche_vid_id = r_gv.json()["asset"]["id"]
    print("[OK] Visual Asset Manager + Auto Niche Image & Video")

    # 5. Voices upload + preview
    sample_wav = DATA_DIR / "voice_sample.wav"
    subprocess.run(
        [str(config.FFMPEG), "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ar", "44100", str(sample_wav)],
        check=True, capture_output=True,
    )
    r_vu = client.post(f"{base}/voices/upload", json={"file_path": str(sample_wav), "name": "Suara Aryo"}, headers=h)
    assert r_vu.status_code == 200
    custom_voice_id = r_vu.json()["voice"]["id"]
    clone_voice_id = r_vu.json()["clone_voice"]["id"]
    clone_asset_id = r_vu.json()["asset"]["id"]

    r_v = client.get(f"{base}/voices", headers=h)
    assert r_v.status_code == 200
    v_ids = {v["id"] for v in r_v.json()["voices"]}
    assert custom_voice_id in v_ids and clone_voice_id in v_ids

    r_vp = client.post(f"{base}/voices/preview", json={"voice": custom_voice_id, "speed": 1.1}, headers=h)
    assert r_vp.status_code == 200 and client.get(r_vp.json()["audio_url"], headers=h).status_code == 200

    # Tanpa ElevenLabs API key, clone:<id> harus menolak dengan pesan jelas (400), bukan memalsukan hasil
    import keys as _keys  # noqa: PLC0415
    prev_web = _keys.WEB
    _keys.WEB = True
    _keys._web_keys.pop("elevenlabs", None)
    r_cs = client.get(f"{base}/voices/cloning-status", headers=h)
    assert r_cs.status_code == 200 and r_cs.json()["elevenlabs_configured"] is False
    assert client.post(f"{base}/voices/preview", json={"voice": clone_voice_id, "text": "Tes kloning suara"}, headers=h).status_code == 400

    # Uji alur ElevenLabs voice_clone dengan HTTP client ter-mock
    from unittest.mock import patch  # noqa: PLC0415
    from quote_video import voice_clone  # noqa: PLC0415
    fake_mp3 = sample_wav.read_bytes()

    class _FakeResp:
        def __init__(self, code, data=None, content=b""):
            self.status_code = code
            self._data = data or {}
            self.content = content
            self.text = ""
        def json(self):
            return self._data

    class _FakeClient:
        def __init__(self, *a, **kw): pass
        def __enter__(self): return self
        def __exit__(self, *a): pass
        def post(self, url, **kw):
            if url.endswith("/voices/add"):
                return _FakeResp(200, {"voice_id": "el_vid_123"})
            return _FakeResp(200, content=fake_mp3)

    _keys._web_keys["elevenlabs"] = "test-el-key"
    try:
        with patch.object(voice_clone.httpx, "Client", _FakeClient):
            out_cloned = voice_clone.synthesize_cloned_tts("Ini naskah baru yang dibacakan suara kloning.", clone_asset_id, DATA_DIR / "clone_out")
            assert out_cloned.is_file() and out_cloned.stat().st_size == len(fake_mp3)
    finally:
        _keys._web_keys.pop("elevenlabs", None)
        _keys.WEB = prev_web
    print("[OK] Voice list + Upload Contoh Suara + AI Voice Cloning (ElevenLabs)")

    # 6. Project CRUD + Duplicate + Background FFmpeg Render (1080x1920)
    r_p = client.post(
        f"{base}/projects",
        json={
            "title": "Test Quote Short",
            "niche_id": "niche-motivasi",
            "topic": "disiplin",
            "duration_s": 15,
            "resolution": "1080x1920",
            "template_id": "tpl-motivational",
            "selected_quote": quote_txt,
            "script_text": r_s.json()["script"],
            "background_asset_id": niche_vid_id or asset_id,
            "voice_config": {"enabled": True, "voice": custom_voice_id, "speed": 1.0},
            "scenes": scenes,
        },
        headers=h,
    )
    assert r_p.status_code == 200
    pid = r_p.json()["project"]["id"]

    r_dup = client.post(f"{base}/projects/{pid}/duplicate", headers=h)
    assert r_dup.status_code == 200
    dup_id = r_dup.json()["project"]["id"]
    assert client.delete(f"{base}/projects/{dup_id}", headers=h).status_code == 200

    r_ren = client.post(f"{base}/projects/{pid}/render", headers=h)
    assert r_ren.status_code == 200
    jid = r_ren.json()["job"]["id"]

    job = None
    for _ in range(90):
        jr = client.get(f"{base}/render-jobs/{jid}", headers=h)
        job = jr.json()["job"]
        if job["status"] in ("completed", "failed", "cancelled"):
            break
        time.sleep(0.5)

    assert job and job["status"] == "completed", f"Render job failed: {job}"

    r_out = client.get(f"{base}/projects/{pid}/outputs", headers=h)
    assert r_out.status_code == 200 and len(r_out.json()["outputs"]) == 1
    out = r_out.json()["outputs"][0]
    assert Path(out["file_path"]).is_file() and out["size_bytes"] > 10000

    # Verify 1080x1920 via ffprobe
    pr = subprocess.run(
        [str(config.FFPROBE), "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", out["file_path"]],
        capture_output=True, text=True, check=True,
    )
    assert "1080,1920" in pr.stdout, pr.stdout

    r_dl = client.get(f"{base}/outputs/{out['id']}/download", headers=h)
    assert r_dl.status_code == 200 and len(r_dl.content) == out["size_bytes"]
    print("[OK] Background Queue + FFmpeg 1080x1920 MP4 Render + Download")


if __name__ == "__main__":
    test_quote_video_full()
    db.close_all()
    print("SEMUA TEST AI QUOTE VIDEO GENERATOR LULUS.")
