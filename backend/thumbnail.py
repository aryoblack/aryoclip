"""Generator thumbnail otomatis menggunakan FFmpeg dan font studio AryoClip."""
from __future__ import annotations

import subprocess
import textwrap
from pathlib import Path

from config import FFMPEG, FONTS


def _pick_font() -> Path | None:
    for name in ("Anton-Regular.ttf", "BebasNeue-Regular.ttf", "ArchivoBlack-Regular.ttf"):
        p = FONTS / name
        if p.is_file():
            return p
    return None


def _escape_drawtext(text: str) -> str:
    return (
        text.replace("\\", "\\\\")
        .replace(":", "\\:")
        .replace("'", "\\'")
        .replace("%", "\\%")
    )


def _ff_path(p: Path) -> str:
    return str(p.resolve()).replace("\\", "/").replace(":", "\\:").replace("'", "\\'")


def generate_clip_thumbnail(
    video_path: Path,
    out_path: Path,
    timestamp_s: float = 0.0,
    text: str = "",
    aspect: str = "16:9",
    with_text: bool = True,
) -> Path:
    """Ekstrak frame video pada timestamp_s dan tambahkan overlay judul hook opsional."""
    if not video_path.is_file():
        raise FileNotFoundError(f"Video tidak ditemukan: {video_path}")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    w, h = (1080, 1920) if aspect == "9:16" else (1280, 720)

    filters = [
        f"scale={w}:{h}:force_original_aspect_ratio=increase",
        f"crop={w}:{h}",
        "setsar=1",
    ]

    clean_text = (text or "").strip()
    if with_text and clean_text:
        max_chars = 16 if aspect == "9:16" else 22
        lines = textwrap.wrap(clean_text.upper(), width=max_chars)[:3]
        font_path = _pick_font()
        font_arg = f"fontfile='{_ff_path(font_path)}':" if font_path else ""
        font_size = 76 if aspect == "9:16" else 84
        line_h = int(font_size * 1.18)
        total_h = line_h * len(lines)
        box_y = int(h * 0.58)
        filters.append(f"drawbox=x=0:y={box_y}:w=iw:h=ih-{box_y}:color=black@0.58:t=fill")
        start_y = int(h * 0.80 - total_h / 2)
        for idx, line in enumerate(lines):
            y_pos = start_y + idx * line_h
            esc = _escape_drawtext(line)
            filters.append(
                f"drawtext={font_arg}text='{esc}':fontcolor=white:fontsize={font_size}:"
                f"borderw=6:bordercolor=black:x=(w-text_w)/2:y={y_pos}"
            )

    cmd = [
        str(FFMPEG),
        "-y",
        "-ss",
        f"{max(0.0, float(timestamp_s)):.3f}",
        "-i",
        str(video_path),
        "-vf",
        ",".join(filters),
        "-frames:v",
        "1",
        "-q:v",
        "2",
        str(out_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    if proc.returncode != 0 or not out_path.is_file():
        raise RuntimeError(f"FFmpeg gagal membuat thumbnail: {proc.stderr[-300:]}")
    return out_path
