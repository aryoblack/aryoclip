"""Timeline Synchronization Engine untuk Voice Studio."""
from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

import config
from voice_studio.script_gen import condense_text_for_duration
from voice_studio.tts_providers import get_voice_provider

MAX_SAFE_ATEMPO = 1.20


def probe_audio_duration(audio_path: Path) -> float:
    cmd = [
        str(config.FFPROBE),
        "-v", "error",
        "-show_entries", "format=duration",
        "-of", "default=noprint_wrappers=1:nokey=1",
        str(audio_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=15)
    try:
        return max(0.1, float((proc.stdout or "").strip()))
    except ValueError:
        return 1.0


def trim_silence_and_tempo(src_audio: Path, dst_audio: Path, tempo: float = 1.0) -> Path:
    """Rapikan hening awal/akhir dan terapkan atempo aman (maks 1.20x) bila perlu."""
    dst_audio.parent.mkdir(parents=True, exist_ok=True)
    safe_tempo = max(0.85, min(MAX_SAFE_ATEMPO, float(tempo)))
    filters = [
        "silenceremove=start_periods=1:start_silence=0.05:start_threshold=-45dB",
        "areverse",
        "silenceremove=start_periods=1:start_silence=0.05:start_threshold=-45dB",
        "areverse",
    ]
    if abs(safe_tempo - 1.0) > 0.02:
        filters.append(f"atempo={safe_tempo:.3f}")

    cmd = [
        str(config.FFMPEG), "-y",
        "-i", str(src_audio),
        "-af", ",".join(filters),
        "-c:a", "pcm_s16le", "-ar", "48000", "-ac", "1",
        str(dst_audio),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=30)
    if proc.returncode != 0 or not dst_audio.is_file() or dst_audio.stat().st_size < 256:
        # Fallback tanpa silenceremove jika audio sangat pendek
        cmd_fb = [
            str(config.FFMPEG), "-y", "-i", str(src_audio),
            "-c:a", "pcm_s16le", "-ar", "48000", "-ac", "1", str(dst_audio),
        ]
        subprocess.run(cmd_fb, check=True, capture_output=True, creationflags=config.NO_WINDOW, timeout=30)
    return dst_audio


def synthesize_and_sync_segment(
    segment: dict[str, Any],
    work_dir: Path,
    *,
    provider_id: str,
    profile: dict[str, Any] | None,
    language: str,
    base_speed: float = 1.0,
    allow_condense: bool = True,
) -> dict[str, Any]:
    """Sintesis satu segmen dan sinkronkan durasinya terhadap slot [start_time, end_time]."""
    prov = get_voice_provider(provider_id)
    text = (segment.get("narration_text") or "").strip()
    if not text:
        raise ValueError("Teks narasi segmen kosong")

    slot_dur = max(0.8, float(segment["end_time"]) - float(segment["start_time"]))
    emotion = str(segment.get("emotion") or "neutral")
    seg_id = segment.get("id") or f"seg_{segment.get('segment_index', 0)}"

    raw_audio = prov.synthesize(
        text,
        work_dir / "raw",
        language=language,
        profile=profile,
        speed=base_speed,
        emotion=emotion,
    )
    clean_wav = work_dir / f"{seg_id}_clean.wav"
    trim_silence_and_tempo(raw_audio, clean_wav, tempo=1.0)
    dur = probe_audio_duration(clean_wav)

    effective_speed = 1.0
    sync_status = "synced"
    final_text = text

    # Jika terlalu panjang melebihi batas aman 1.20x, coba ringkas naskah sekali
    if dur > slot_dur * MAX_SAFE_ATEMPO and allow_condense:
        condensed = condense_text_for_duration(text, slot_dur, language=language)
        if condensed and condensed != text:
            raw2 = prov.synthesize(
                condensed,
                work_dir / "raw",
                language=language,
                profile=profile,
                speed=base_speed,
                emotion=emotion,
            )
            clean2 = work_dir / f"{seg_id}_cond.wav"
            trim_silence_and_tempo(raw2, clean2, tempo=1.0)
            dur2 = probe_audio_duration(clean2)
            if dur2 < dur:
                clean_wav = clean2
                dur = dur2
                final_text = condensed

    if dur > slot_dur:
        needed_tempo = dur / slot_dur
        if needed_tempo <= MAX_SAFE_ATEMPO:
            paced_wav = work_dir / f"{seg_id}_paced.wav"
            trim_silence_and_tempo(clean_wav, paced_wav, tempo=needed_tempo)
            clean_wav = paced_wav
            dur = probe_audio_duration(clean_wav)
            effective_speed = round(needed_tempo, 2)
            sync_status = "adjusted"
        else:
            # Jangan percepat suara secara ekstrem (> 1.20x) — beri warning jelas
            sync_status = "warning"

    return {
        "audio_path": str(clean_wav),
        "audio_duration": round(dur, 2),
        "effective_speed": effective_speed,
        "sync_status": sync_status,
        "narration_text": final_text,
        "cloning_active": prov.capabilities.supports_cloning,
        "provider_label": prov.capabilities.label,
    }


def resolve_timeline_overlaps(segments: list[dict[str, Any]], pause_s: float = 0.2) -> list[dict[str, Any]]:
    """Pastikan tidak ada audio segmen yang bertabrakan dengan segmen berikutnya."""
    ordered = sorted(segments, key=lambda s: (float(s["start_time"]), int(s.get("segment_index", 0))))
    cursor = 0.0
    for seg in ordered:
        start = max(float(seg["start_time"]), cursor)
        dur = float(seg.get("audio_duration") or 0)
        seg["effective_start"] = round(start, 3)
        seg["effective_end"] = round(max(float(seg["end_time"]), start + dur), 3)
        if start > float(seg["start_time"]) + 0.05 and seg.get("sync_status") == "synced":
            seg["sync_status"] = "shifted"
        cursor = start + dur + max(0.0, float(pause_s))
    return ordered
