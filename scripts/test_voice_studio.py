"""Comprehensive Integration & Regression Tests for AryoClip Voice Studio."""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
os.environ["ARYOCLIP_ENGINE"] = str(ROOT / "engine")
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-vs-test-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)
sys.path.insert(0, str(ROOT / "backend"))

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from voice_studio import analyzer, mixer, profiles, script_gen, sync, tts_providers  # noqa: E402


def _make_silent_video(out_mp4: Path, dur_s: float = 6.0) -> None:
    subprocess.run(
        [
            str(config.FFMPEG), "-y",
            "-f", "lavfi", "-i", f"testsrc2=size=640x360:rate=24:duration={dur_s}",
            "-c:v", "libx264", "-pix_fmt", "yuv420p",
            str(out_mp4),
        ],
        check=True,
        capture_output=True,
    )


def _make_tone_wav(out_wav: Path, dur_s: float = 4.0, volume: float = 0.35) -> None:
    subprocess.run(
        [
            str(config.FFMPEG), "-y",
            "-f", "lavfi", "-i", f"sine=frequency=260:duration={dur_s}",
            "-af", f"volume={volume}",
            "-c:a", "pcm_s16le", "-ar", "44100", "-ac", "1",
            str(out_wav),
        ],
        check=True,
        capture_output=True,
    )


def run_all_tests() -> None:
    config.DATA = DATA_DIR
    db.init()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # 1. SQLite Migration Check
    tables = {r["name"] for r in db.all_("SELECT name FROM sqlite_master WHERE type='table'")}
    for expected in ("voice_profiles", "voiceover_projects", "voiceover_scripts", "voiceover_segments", "voiceover_exports"):
        assert expected in tables, f"Missing table: {expected}"
    print("[OK] 1. SQLite schema & migration")

    # 2. Sample Audio Validation & Consent Enforcement + Profile CRUD
    good_wav = DATA_DIR / "good_sample.wav"
    _make_tone_wav(good_wav, dur_s=4.0, volume=0.35)
    quiet_wav = DATA_DIR / "quiet_sample.wav"
    _make_tone_wav(quiet_wav, dur_s=4.0, volume=0.001)
    bad_wav = DATA_DIR / "corrupt.wav"
    bad_wav.write_bytes(b"not-a-valid-wav")

    rep_good = profiles.validate_voice_sample(good_wav, provider="edge-tts")
    assert rep_good["passed"] and rep_good["quality_score"] >= 70, rep_good

    rep_quiet = profiles.validate_voice_sample(quiet_wav, provider="edge-tts")
    assert not rep_quiet["passed"], rep_quiet

    try:
        profiles.validate_voice_sample(bad_wav)
        raise AssertionError("Corrupt WAV should fail validation")
    except ValueError:
        pass

    # Consent required
    r_noconsent = client.post(
        "/voice-studio/profiles",
        json={"name": "NoConsent", "sample_path": str(good_wav), "provider": "edge-tts", "consent_confirmed": False},
        headers=h,
    )
    assert r_noconsent.status_code == 400, r_noconsent.text

    # Create, Rename, List, Delete
    r_prof = client.post(
        "/voice-studio/profiles",
        json={"name": "Suara Uji", "sample_path": str(good_wav), "provider": "edge-tts", "language": "id", "consent_confirmed": True},
        headers=h,
    )
    assert r_prof.status_code == 200, r_prof.text
    prof = r_prof.json()["profile"]
    pid = prof["id"]

    r_ren = client.patch(f"/voice-studio/profiles/{pid}", json={"name": "Suara Uji Baru"}, headers=h)
    assert r_ren.status_code == 200 and r_ren.json()["profile"]["name"] == "Suara Uji Baru"

    r_list = client.get("/voice-studio/profiles", headers=h)
    assert any(p["id"] == pid for p in r_list.json()["profiles"])
    print("[OK] 2. Voice profile CRUD & audio quality validation")

    # 3. Failed Provider Testing (ElevenLabs without API key)
    r_el = client.post(
        "/voice-studio/profiles",
        json={"name": "EL Test", "sample_path": str(good_wav), "provider": "elevenlabs", "language": "id", "consent_confirmed": True},
        headers=h,
    )
    assert r_el.status_code == 200
    el_pid = r_el.json()["profile"]["id"]
    with patch("keys.get", return_value=""):
        r_fail = client.post(f"/voice-studio/profiles/{el_pid}/test", json={}, headers=h)
        assert r_fail.status_code == 500 and "ElevenLabs" in r_fail.text
    client.delete(f"/voice-studio/profiles/{el_pid}?delete_file=true", headers=h)
    print("[OK] 3. Failed provider error handling")

    # 4. Presets & Providers endpoints
    assert len(client.get("/voice-studio/presets", headers=h).json()["presets"]) == 10
    provs = client.get("/voice-studio/providers", headers=h).json()["providers"]
    assert any(p["id"] == "elevenlabs" and p["supports_cloning"] for p in provs)
    assert any(p["id"] == "edge-tts" and not p["supports_cloning"] for p in provs)
    print("[OK] 4. Presets (10) & provider capability honesty")

    # 5. Video Analysis + Script Generation + Partial Segment Synthesis + Sync + Mixing + Export
    vid = DATA_DIR / "silent_demo.mp4"
    _make_silent_video(vid, dur_s=6.0)
    bgm = DATA_DIR / "bgm.wav"
    _make_tone_wav(bgm, dur_s=3.0, volume=0.15)

    r_proj = client.post(
        "/voice-studio/projects",
        json={
            "video_path": str(vid),
            "project_name": "Demo Voice Studio",
            "voice_profile_id": pid,
            "narration_style": "Documentary",
            "language": "id",
            "bgm_path": str(bgm),
            "bgm_volume": 0.15,
            "mute_original": True,
        },
        headers=h,
    )
    assert r_proj.status_code == 200, r_proj.text
    proj_id = r_proj.json()["project"]["id"]

    # Analyze (async)
    with patch("keys.get", return_value=""):
        r_an = client.post(f"/voice-studio/projects/{proj_id}/analyze", json={"topic_hint": "Demo layar"}, headers=h)
        assert r_an.status_code == 200
        for _ in range(30):
            st = client.get(f"/voice-studio/projects/{proj_id}", headers=h).json()["project"]["status"]
            if st in ("analyzed", "error"):
                break
            time.sleep(0.3)
        assert st == "analyzed", f"Analysis status={st}"

        # Script generation
        r_sc = client.post(f"/voice-studio/projects/{proj_id}/script", json={"niche": "Tutorial"}, headers=h)
        assert r_sc.status_code == 200, r_sc.text
        segs = r_sc.json()["segments"]
        assert len(segs) >= 2

    # Mock TTS synthesis to deterministic local WAV so test runs offline & fast
    def _fake_synth(text, out_dir, **kwargs):
        out_dir.mkdir(parents=True, exist_ok=True)
        w = out_dir / f"fake_{db.new_id()[:6]}.wav"
        _make_tone_wav(w, dur_s=1.8, volume=0.35)
        return w

    with patch.object(tts_providers.EdgeTTSVoiceProvider, "synthesize", side_effect=_fake_synth):
        # Partial regeneration on segment 0
        r_reg = client.post(f"/voice-studio/segments/{segs[0]['id']}/regenerate", headers=h)
        assert r_reg.status_code == 200, r_reg.text
        assert r_reg.json()["segment"]["generation_status"] == "done"

        # Synthesize remaining segments
        r_syn = client.post(f"/voice-studio/projects/{proj_id}/synthesize?only_pending=true", headers=h)
        assert r_syn.status_code == 200
        for _ in range(30):
            st = client.get(f"/voice-studio/projects/{proj_id}", headers=h).json()["project"]["status"]
            if st in ("voiced", "error"):
                break
            time.sleep(0.3)
        assert st == "voiced", f"Synth status={st}"

    # Preview mixed audio (with BGM ducking)
    r_prev = client.post(f"/voice-studio/projects/{proj_id}/preview-audio", headers=h)
    assert r_prev.status_code == 200, r_prev.text
    assert r_prev.json()["audio_url"]

    # Export final MP4 + SRT
    r_exp = client.post(f"/voice-studio/projects/{proj_id}/export", json={"aspect": "16:9"}, headers=h)
    assert r_exp.status_code == 200
    for _ in range(60):
        full = client.get(f"/voice-studio/projects/{proj_id}", headers=h).json()
        st = full["project"]["status"]
        if st in ("done", "error"):
            break
        time.sleep(0.4)
    assert st == "done", f"Export status={st} err={full['project'].get('error')}"
    assert len(full["exports"]) == 1
    out_mp4 = Path(full["exports"][0]["output_path"])
    assert out_mp4.is_file() and out_mp4.stat().st_size > 5000
    print("[OK] 5. Video analysis, script, partial regen, sync, BGM ducking & MP4 export")

    # Delete profile + file cleanup check
    sample_file = Path(prof["sample_path"])
    r_del = client.delete(f"/voice-studio/profiles/{pid}?delete_file=true", headers=h)
    assert r_del.status_code == 200 and r_del.json()["sample_file_deleted"] is True
    assert not sample_file.exists()
    print("[OK] 6. Profile deletion & sample file cleanup")


if __name__ == "__main__":
    run_all_tests()
    db.close_all()
    print("SEMUA TEST VOICE STUDIO LULUS.")
