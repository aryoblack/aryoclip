"""Quality Control: validasi integritas video, durasi, resolusi, audio, subtitle, aturan campaign, duplikat & izin."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess
from typing import Any

import config
import db


def _ffprobe_streams(video_path: Path) -> dict[str, Any]:
    cmd = [
        str(config.FFPROBE), "-v", "error",
        "-show_entries", "stream=codec_type,width,height:format=duration",
        "-of", "json",
        str(video_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=20)
    if proc.returncode != 0:
        raise RuntimeError(f"ffprobe gagal: {proc.stderr[-180:]}")
    return json.loads(proc.stdout or "{}")


def _file_sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def validate_clip_qc(clip_id: str, campaign_id: str | None = None) -> dict[str, Any]:
    """Jalankan pemeriksaan Quality Control menyeluruh sebelum klip dipublikasikan."""
    clip = db.one("SELECT * FROM clips WHERE id=?", (clip_id,))
    if not clip:
        raise KeyError("Klip tidak ditemukan")

    checks: list[dict[str, Any]] = []
    errors: list[str] = []
    warnings: list[str] = []

    def _add(name: str, ok: bool, detail: str, fatal: bool = True) -> None:
        checks.append({"name": name, "ok": ok, "detail": detail})
        if not ok:
            if fatal:
                errors.append(f"{name}: {detail}")
            else:
                warnings.append(f"{name}: {detail}")

    out_path = Path(clip.get("output_path") or "")
    file_ok = out_path.is_file() and out_path.stat().st_size > 4096
    _add("video_integrity", file_ok, str(out_path) if file_ok else "File hasil render belum tersedia atau korup")

    dur_actual = max(0.0, float(clip["end_s"]) - float(clip["start_s"]))
    has_video, has_audio, w, h = False, False, 0, 0
    if file_ok:
        try:
            info = _ffprobe_streams(out_path)
            streams = info.get("streams") or []
            v_streams = [s for s in streams if s.get("codec_type") == "video"]
            a_streams = [s for s in streams if s.get("codec_type") == "audio"]
            has_video = bool(v_streams)
            has_audio = bool(a_streams)
            if v_streams:
                w = int(v_streams[0].get("width") or 0)
                h = int(v_streams[0].get("height") or 0)
            dur_fmt = float((info.get("format") or {}).get("duration") or dur_actual)
            if dur_fmt > 0:
                dur_actual = dur_fmt
        except Exception as exc:  # noqa: BLE001
            _add("ffprobe_stream", False, str(exc))

    if file_ok:
        _add("video_stream", has_video, f"{w}x{h}" if has_video else "Stream video tidak ditemukan")
        _add("audio_stream", has_audio, "Audio OK" if has_audio else "Stream audio tidak ditemukan")
        res_ok = (w >= 720 and h >= 720)
        _add("resolution", res_ok, f"{w}x{h}" if res_ok else f"Resolusi terlalu kecil ({w}x{h})")

    # Campaign rules & duration check
    min_d, max_d = 3.0, 180.0
    req_tags: list[str] = []
    req_mentions: list[str] = []
    qc_strict = True
    if campaign_id:
        rule = db.one("SELECT * FROM campaign_rules WHERE campaign_id=?", (campaign_id,))
        if rule:
            min_d = float(rule.get("min_duration_s") or min_d)
            max_d = float(rule.get("max_duration_s") or max_d)
            qc_strict = bool(rule.get("qc_strict", 1))
            try:
                req_tags = [str(x).lower() for x in json.loads(rule.get("required_hashtags_json") or "[]") if str(x).strip()]
                req_mentions = [str(x).lower() for x in json.loads(rule.get("required_mentions_json") or "[]") if str(x).strip()]
            except json.JSONDecodeError:
                pass

    dur_ok = (min_d - 0.5) <= dur_actual <= (max_d + 0.5)
    _add("duration", dur_ok, f"{dur_actual:.1f}d (batas {min_d:.0f}-{max_d:.0f}d)", fatal=qc_strict)

    # Subtitle check
    if clip.get("subtitle_on", 1):
        tr = db.one("SELECT words FROM transcripts WHERE session_id=?", (clip["session_id"],))
        words = json.loads(tr.get("words") or "[]") if tr else []
        sub_ok = any(float(w.get("e") or 0) >= float(clip["start_s"]) and float(w.get("s") or 0) <= float(clip["end_s"]) for w in words)
        _add("subtitle", sub_ok, "Kata subtitle tersedia" if sub_ok else "Kata subtitle kosong pada rentang klip", fatal=False)

    # Campaign metadata hashtags & mentions
    if req_tags or req_mentions:
        meta = db.one("SELECT caption, hashtags_json FROM clip_metadata WHERE clip_id=? ORDER BY created_at DESC LIMIT 1", (clip_id,))
        cap_txt = ((meta.get("caption") if meta else "") or clip.get("social_caption") or "").lower()
        tags_txt = (meta.get("hashtags_json") if meta else "[]").lower()
        combined = f"{cap_txt} {tags_txt}"
        missing_tags = [t for t in req_tags if t not in combined]
        missing_mentions = [m for m in req_mentions if m not in combined]
        rules_ok = not missing_tags and not missing_mentions
        _add(
            "campaign_rules",
            rules_ok,
            "Sesuai aturan hashtag/mention" if rules_ok else f"Kurang: {missing_tags + missing_mentions}",
            fatal=qc_strict,
        )

    # Duplicate content check
    cand = db.one("SELECT is_duplicate FROM clip_candidates WHERE clip_id=?", (clip_id,))
    is_dup = bool(cand and cand.get("is_duplicate"))
    _add("duplicate_check", not is_dup, "Unik" if not is_dup else "Kandidat ditandai duplikat", fatal=True)

    # Copyright / permission check on campaign source
    if campaign_id:
        src = db.one(
            "SELECT license_verified FROM campaign_sources WHERE campaign_id=? AND (session_id=? OR session_id IS NULL) LIMIT 1",
            (campaign_id, clip["session_id"]),
        )
        if src is not None:
            lic_ok = bool(src.get("license_verified"))
            _add("copyright_permission", lic_ok, "Izin penggunaan terverifikasi" if lic_ok else "Sumber belum terverifikasi hak pakainya", fatal=False)

    file_hash = _file_sha256(out_path)[:16] if file_ok else ""
    return {
        "clip_id": clip_id,
        "passed": len(errors) == 0,
        "checks": checks,
        "errors": errors,
        "warnings": warnings,
        "file_hash": file_hash,
    }
