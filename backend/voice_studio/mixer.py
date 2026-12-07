"""FFmpeg Audio Mixing & Final Video Export Engine untuk Voice Studio."""
from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any

import captions
import config
import narrator
from voice_studio.sync import resolve_timeline_overlaps


def build_voiceover_mix(
    segments: list[dict[str, Any]],
    out_wav: Path,
    *,
    video_path: Path,
    total_duration_s: float,
    bgm_path: str = "",
    bgm_volume: float = 0.18,
    mute_original: bool = True,
    pause_s: float = 0.2,
) -> tuple[Path, list[dict[str, Any]]]:
    """Gabungkan semua segmen voiceover pada timestamp masing-masing + normalisasi + BGM ducking."""
    valid = [s for s in segments if s.get("audio_path") and Path(s["audio_path"]).is_file()]
    if not valid:
        raise ValueError("Belum ada segmen audio yang selesai di-generate")

    placed = resolve_timeline_overlaps(valid, pause_s=pause_s)
    max_end = max(total_duration_s, max(float(s["effective_end"]) for s in placed))

    out_wav.parent.mkdir(parents=True, exist_ok=True)
    cmd = [str(config.FFMPEG), "-y"]
    for s in placed:
        cmd.extend(["-i", str(s["audio_path"])])

    has_bgm = bool(bgm_path and Path(bgm_path).is_file())
    bgm_idx = len(placed) if has_bgm else -1
    if has_bgm:
        cmd.extend(["-stream_loop", "-1", "-i", str(bgm_path)])

    orig_idx = len(placed) + (1 if has_bgm else 0)
    include_orig = (not mute_original) and _has_audio_stream(video_path)
    if include_orig:
        cmd.extend(["-i", str(video_path)])

    chains: list[str] = []
    vo_labels: list[str] = []
    for i, s in enumerate(placed):
        delay_ms = max(0, int(round(float(s["effective_start"]) * 1000)))
        lbl = f"vo{i}"
        chains.append(
            f"[{i}:a]aformat=sample_rates=48000:channel_layouts=stereo,"
            f"afade=t=in:st=0:d=0.03,adelay={delay_ms}|{delay_ms}[{lbl}]"
        )
        vo_labels.append(f"[{lbl}]")

    if len(vo_labels) == 1:
        chains.append(f"{vo_labels[0]}apad=whole_dur={max_end:.3f}[vo_raw]")
    else:
        chains.append(
            f"{''.join(vo_labels)}amix=inputs={len(vo_labels)}:duration=longest:dropout_transition=0:normalize=0,"
            f"apad=whole_dur={max_end:.3f}[vo_raw]"
        )

    # Normalisasi voiceover agar jernih dan bebas clipping
    chains.append("[vo_raw]loudnorm=I=-16:TP=-1.5:LRA=11[vo_norm]")

    if has_bgm and include_orig:
        vol = max(0.02, min(0.6, float(bgm_volume)))
        chains.append("[vo_norm]asplit=2[vo_sc][vo_out]")
        chains.append(f"[{bgm_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,volume={vol:.2f},atrim=0:{max_end:.3f}[bgm_t]")
        chains.append("[bgm_t][vo_sc]sidechaincompress=threshold=0.02:ratio=6:attack=50:release=350[bgm_duck]")
        chains.append(f"[{orig_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,volume=0.20,atrim=0:{max_end:.3f}[orig_t]")
        chains.append("[vo_out][bgm_duck][orig_t]amix=inputs=3:duration=first:normalize=0,alimiter=limit=0.95[mix]")
    elif has_bgm:
        vol = max(0.02, min(0.6, float(bgm_volume)))
        chains.append("[vo_norm]asplit=2[vo_sc][vo_out]")
        chains.append(f"[{bgm_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,volume={vol:.2f},atrim=0:{max_end:.3f}[bgm_t]")
        chains.append("[bgm_t][vo_sc]sidechaincompress=threshold=0.02:ratio=6:attack=50:release=350[bgm_duck]")
        chains.append("[vo_out][bgm_duck]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.95[mix]")
    elif include_orig:
        chains.append(f"[{orig_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,volume=0.22,atrim=0:{max_end:.3f}[orig_t]")
        chains.append("[vo_norm][orig_t]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.95[mix]")
    else:
        chains.append("[vo_norm]alimiter=limit=0.95[mix]")

    cmd.extend([
        "-filter_complex", ";".join(chains),
        "-map", "[mix]",
        "-t", f"{max_end:.3f}",
        "-c:a", "pcm_s16le", "-ar", "48000", "-ac", "2",
        str(out_wav),
    ])
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=180)
    if proc.returncode != 0 or not out_wav.is_file():
        raise RuntimeError(f"FFmpeg audio mixing gagal: {proc.stderr[-350:]}")
    return out_wav, placed


def _has_audio_stream(video_path: Path) -> bool:
    cmd = [
        str(config.FFPROBE), "-v", "error",
        "-select_streams", "a:0", "-show_entries", "stream=index",
        "-of", "csv=p=0", str(video_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=10)
    return bool((proc.stdout or "").strip())


def build_segment_words(placed_segments: list[dict[str, Any]]) -> list[dict[str, Any]]:
    words: list[dict[str, Any]] = []
    for seg in placed_segments:
        tokens = [w for w in (seg.get("narration_text") or "").split() if w.strip()]
        if not tokens:
            continue
        start = float(seg.get("effective_start") or seg.get("start_time") or 0)
        dur = max(0.5, float(seg.get("audio_duration") or (float(seg["end_time"]) - start)))
        weights = [max(2, len(t)) for t in tokens]
        total_w = sum(weights)
        cur = start + 0.02
        usable = max(0.4, dur - 0.04)
        for tok, w in zip(tokens, weights):
            span = usable * (w / total_w)
            words.append({"t": tok, "s": round(cur, 3), "e": round(cur + span, 3)})
            cur += span
    return words


def export_voiceover_video(
    video_path: Path,
    mixed_audio: Path,
    placed_segments: list[dict[str, Any]],
    out_mp4: Path,
    out_srt: Path,
    work_dir: Path,
    *,
    style: dict[str, Any] | None = None,
    aspect: str = "16:9",
) -> tuple[Path, Path]:
    """Render video final dengan audio hasil mixing + subtitle ASS/SRT tersinkronisasi."""
    words = build_segment_words(placed_segments)
    out_mp4.parent.mkdir(parents=True, exist_ok=True)
    out_srt.parent.mkdir(parents=True, exist_ok=True)
    _, srt_text = narrator.render_narrated_video(
        video_path,
        mixed_audio,
        words,
        out_mp4,
        work_dir,
        style=style,
        aspect=aspect,
    )
    out_srt.write_text(srt_text, encoding="utf-8")
    return out_mp4, out_srt
