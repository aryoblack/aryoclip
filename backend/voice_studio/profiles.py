"""Voice Profile Management & Sample Audio Quality Validation."""
from __future__ import annotations

import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any

import config
import db

ALLOWED_SAMPLE_EXTS = {".wav", ".mp3", ".m4a"}
RECORDABLE_EXTS = {".wav", ".mp3", ".m4a", ".webm", ".ogg"}


def profiles_dir() -> Path:
    d = config.DATA / "voice_profiles"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _probe_audio(path: Path) -> dict[str, Any]:
    if not path.is_file() or path.stat().st_size == 0:
        raise FileNotFoundError(f"File sampel suara tidak ditemukan atau kosong: {path}")
    cmd = [
        str(config.FFPROBE),
        "-v", "error",
        "-select_streams", "a:0",
        "-show_entries", "stream=codec_name,sample_rate,channels:format=duration",
        "-of", "json",
        str(path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=20)
    if proc.returncode != 0:
        raise ValueError(f"File audio rusak atau tidak dapat dibaca: {proc.stderr[-200:]}")
    try:
        data = json.loads(proc.stdout or "{}")
    except json.JSONDecodeError as exc:
        raise ValueError("Metadata audio tidak valid") from exc
    streams = data.get("streams") or []
    if not streams:
        raise ValueError("File tidak memiliki track audio yang valid")
    fmt = data.get("format") or {}
    dur = float(fmt.get("duration") or 0)
    if dur <= 0:
        raise ValueError("Durasi audio tidak valid (0 detik)")
    return {
        "duration_s": round(dur, 2),
        "codec": streams[0].get("codec_name") or "",
        "sample_rate": int(streams[0].get("sample_rate") or 0),
        "channels": int(streams[0].get("channels") or 1),
    }


def validate_voice_sample(sample_path: Path, provider: str = "edge-tts") -> dict[str, Any]:
    """Validasi kualitas sampel suara (integritas, durasi, volume, clipping, noise/silence)."""
    ext = sample_path.suffix.lower()
    if ext not in ALLOWED_SAMPLE_EXTS:
        raise ValueError(f"Format {ext or '(tanpa ekstensi)'} tidak didukung. Gunakan WAV, MP3, atau M4A.")

    info = _probe_audio(sample_path)
    dur = info["duration_s"]

    cmd = [
        str(config.FFMPEG),
        "-hide_banner",
        "-i", str(sample_path),
        "-af", "volumedetect,silencedetect=noise=-38dB:d=0.6",
        "-f", "null",
        "-",
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=45)
    if proc.returncode != 0:
        raise ValueError("Audio gagal didekode oleh FFmpeg (kemungkinan file korup)")

    log = proc.stderr or ""
    mean_m = re.search(r"mean_volume:\s*(-?[\d.]+)\s*dB", log)
    max_m = re.search(r"max_volume:\s*(-?[\d.]+)\s*dB", log)
    mean_db = float(mean_m.group(1)) if mean_m else -30.0
    max_db = float(max_m.group(1)) if max_m else -3.0

    silence_matches = re.findall(r"silence_duration:\s*([\d.]+)", log)
    total_silence = sum(float(x) for x in silence_matches)
    silence_ratio = min(1.0, total_silence / max(dur, 0.1))

    errors: list[str] = []
    warnings: list[str] = []
    score = 100

    min_dur = 10.0 if provider == "elevenlabs" else 3.0
    if dur < 3.0:
        errors.append(f"Durasi terlalu pendek ({dur:.1f}s). Minimal 3 detik.")
        score -= 45
    elif dur < min_dur:
        warnings.append(f"Durasi {dur:.1f}s cukup singkat; disarankan minimal {min_dur:.0f}s untuk hasil kloning optimal.")
        score -= 15
    elif dur > 300.0:
        warnings.append("Durasi sampel lebih dari 5 menit; potong ke 15–60 detik terbaik agar lebih cepat.")
        score -= 5

    if mean_db < -42.0:
        errors.append(f"Volume suara terlalu pelan ({mean_db:.1f} dB). Rekam lebih dekat ke mikrofon.")
        score -= 35
    elif mean_db < -32.0:
        warnings.append(f"Volume agak pelan ({mean_db:.1f} dB).")
        score -= 12

    if max_db >= -0.1:
        warnings.append(f"Terdeteksi potensi clipping ({max_db:.1f} dB). Turunkan gain mikrofon sedikit.")
        score -= 18

    if silence_ratio > 0.75:
        errors.append(f"Terlalu banyak jeda/hening ({silence_ratio * 100:.0f}%). Suara kurang jelas/kontinu.")
        score -= 30
    elif silence_ratio > 0.50:
        warnings.append(f"Cukup banyak jeda hening ({silence_ratio * 100:.0f}%).")
        score -= 10

    if info["sample_rate"] and info["sample_rate"] < 16000:
        warnings.append(f"Sample rate rendah ({info['sample_rate']} Hz). Disarankan >= 22050 Hz.")
        score -= 10

    score = max(0, min(100, int(score)))
    passed = len(errors) == 0

    return {
        "passed": passed,
        "quality_score": score,
        "duration_s": dur,
        "sample_rate": info["sample_rate"],
        "channels": info["channels"],
        "mean_db": round(mean_db, 1),
        "max_db": round(max_db, 1),
        "silence_ratio": round(silence_ratio, 3),
        "errors": errors,
        "warnings": warnings,
    }


def save_uploaded_sample(raw_bytes: bytes, original_filename: str) -> Path:
    """Simpan sampel suara ke direktori profil. Konversi WebM/OGG rekaman browser ke WAV."""
    if not raw_bytes:
        raise ValueError("File sampel suara kosong")
    ext = Path(original_filename or "sample.wav").suffix.lower()
    if ext not in RECORDABLE_EXTS:
        raise ValueError(f"Format {ext} tidak didukung. Gunakan WAV, MP3, atau M4A.")

    pid = db.new_id()[:10]
    out_dir = profiles_dir()
    if ext in ALLOWED_SAMPLE_EXTS:
        dest = out_dir / f"sample_{pid}{ext}"
        dest.write_bytes(raw_bytes)
        return dest

    # Rekaman browser (webm/ogg) dikonversi ke WAV 44.1kHz mono bersih
    with tempfile.TemporaryDirectory(prefix="aryoclip-rec-") as td:
        tmp_in = Path(td) / f"rec{ext}"
        tmp_in.write_bytes(raw_bytes)
        dest = out_dir / f"sample_{pid}.wav"
        cmd = [
            str(config.FFMPEG), "-y", "-i", str(tmp_in),
            "-vn", "-ac", "1", "-ar", "44100", "-c:a", "pcm_s16le",
            str(dest),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=30)
        if proc.returncode != 0 or not dest.is_file():
            raise ValueError(f"Gagal mengonversi rekaman suara: {proc.stderr[-200:]}")
        return dest


def create_profile(
    name: str,
    sample_path: str,
    provider: str = "edge-tts",
    language: str = "id",
    consent_confirmed: bool = False,
    provider_voice_id: str = "",
) -> dict[str, Any]:
    clean_name = (name or "").strip()
    if not clean_name:
        raise ValueError("Nama profil suara wajib diisi")
    if not consent_confirmed:
        raise ValueError(
            "Konfirmasi izin pemilik suara wajib dicentang. Voice cloning hanya boleh menggunakan suara sendiri atau dengan izin resmi."
        )

    src = Path(sample_path)
    report = validate_voice_sample(src, provider=provider)
    if not report["passed"]:
        raise ValueError(" ".join(report["errors"]))

    # Salin ke folder voice_profiles jika berasal dari lokasi luar agar aman dikelola
    prof_root = profiles_dir().resolve()
    if src.resolve().parent != prof_root:
        dest = prof_root / f"sample_{db.new_id()[:10]}{src.suffix.lower()}"
        shutil.copy2(src, dest)
        managed_path = str(dest)
    else:
        managed_path = str(src.resolve())

    pid = db.new_id()[:12]
    ts = db.now()
    db.exec_(
        """INSERT INTO voice_profiles
           (id, name, sample_path, provider, provider_voice_id, language, quality_score,
            quality_report, duration_s, consent_confirmed, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
        (
            pid,
            clean_name[:80],
            managed_path,
            provider,
            (provider_voice_id or "").strip(),
            language if language in ("id", "en") else "id",
            report["quality_score"],
            json.dumps(report),
            report["duration_s"],
            1,
            ts,
            ts,
        ),
    )
    return get_profile(pid)


def _hydrate_profile(row: dict[str, Any] | None) -> dict[str, Any] | None:
    if not row:
        return None
    try:
        row["quality_report"] = json.loads(row.get("quality_report") or "{}")
    except json.JSONDecodeError:
        row["quality_report"] = {}
    row["consent_confirmed"] = bool(row.get("consent_confirmed"))
    row["sample_exists"] = bool(row.get("sample_path") and Path(row["sample_path"]).is_file())
    return row


def list_profiles() -> list[dict[str, Any]]:
    rows = db.all_("SELECT * FROM voice_profiles ORDER BY created_at DESC")
    return [_hydrate_profile(r) for r in rows if r]


def get_profile(profile_id: str) -> dict[str, Any]:
    row = db.one("SELECT * FROM voice_profiles WHERE id=?", (profile_id,))
    if not row:
        raise KeyError("Profil suara tidak ditemukan")
    return _hydrate_profile(row)  # type: ignore[return-value]


def rename_profile(profile_id: str, new_name: str) -> dict[str, Any]:
    get_profile(profile_id)
    clean = (new_name or "").strip()
    if not clean:
        raise ValueError("Nama profil suara tidak boleh kosong")
    db.exec_("UPDATE voice_profiles SET name=?, updated_at=? WHERE id=?", (clean[:80], db.now(), profile_id))
    return get_profile(profile_id)


def delete_profile(profile_id: str, delete_sample_file: bool = True) -> dict[str, Any]:
    prof = get_profile(profile_id)
    sample = Path(prof.get("sample_path") or "")
    db.exec_("DELETE FROM voice_profiles WHERE id=?", (profile_id,))
    deleted_file = False
    if delete_sample_file and sample.is_file():
        try:
            # Hanya hapus file jika berada di dalam direktori voice_profiles terkelola
            if sample.resolve().parent == profiles_dir().resolve():
                sample.unlink(missing_ok=True)
                deleted_file = True
        except OSError:
            pass
    return {"deleted": True, "id": profile_id, "sample_file_deleted": deleted_file}
