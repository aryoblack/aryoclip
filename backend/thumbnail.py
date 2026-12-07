"""Generator thumbnail otomatis menggunakan FFmpeg dan font studio AryoClip."""
from __future__ import annotations

import subprocess
import textwrap
from pathlib import Path

from config import FFMPEG, FFPROBE, FONTS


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


def _probe_video_dimensions(video_path: Path) -> tuple[int, int] | None:
    try:
        proc = subprocess.run(
            [
                str(FFPROBE),
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=s=x:p=0",
                str(video_path),
            ],
            capture_output=True,
            text=True,
            timeout=15,
        )
        if proc.returncode != 0:
            return None
        line = proc.stdout.strip().splitlines()[0]
        w_s, h_s = line.split("x", 1)
        w, h = int(w_s), int(h_s)
        return (w, h) if w > 0 and h > 0 else None
    except Exception:
        return None


def _resolve_thumbnail_size(video_path: Path, aspect: str) -> tuple[int, int]:
    if aspect == "9:16":
        return (1080, 1920)
    if aspect == "16:9":
        return (1280, 720)
    if aspect == "1:1":
        return (1080, 1080)
    if aspect == "4:5":
        return (1080, 1350)

    dims = _probe_video_dimensions(video_path)
    if dims:
        vw, vh = dims
        ratio = vw / vh
        if abs(ratio - 16.0 / 9.0) < 0.04:
            return (1280, 720)
        if abs(ratio - 9.0 / 16.0) < 0.04:
            return (1080, 1920)
        if abs(ratio - 1.0) < 0.04:
            return (1080, 1080)
        if abs(ratio - 4.0 / 5.0) < 0.04:
            return (1080, 1350)
        if vw >= vh:
            return (1280, max(2, (round(1280.0 / ratio) // 2) * 2))
        return (1080, max(2, (round(1080.0 / ratio) // 2) * 2))
    return (1280, 720)


def generate_clip_thumbnail(
    video_path: Path,
    out_path: Path,
    timestamp_s: float = 0.0,
    text: str = "",
    aspect: str = "auto",
    with_text: bool = True,
    badge: str = "",
) -> Path:
    """Ekstrak frame video pada timestamp_s dengan color pop sinematik, gradient scrim, dan tipografi hook two-tone."""
    if not video_path.is_file():
        raise FileNotFoundError(f"Video tidak ditemukan: {video_path}")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    w, h = _resolve_thumbnail_size(video_path, aspect)
    is_vert = h > w

    filters = [
        f"scale={w}:{h}:force_original_aspect_ratio=increase",
        f"crop={w}:{h}",
        "setsar=1",
        # Color pop & ketajaman sinematik agar subjek menonjol di feed
        "eq=contrast=1.12:saturation=1.22:brightness=0.02",
        "unsharp=5:5:0.8:5:5:0.0",
        "vignette=PI/4",
        # Bingkai tipis aksen amber-gold agar thumbnail menonjol
        "drawbox=x=0:y=0:w=iw:h=ih:color=0xF59E0B@0.75:t=8",
    ]

    font_path = _pick_font()
    font_arg = f"fontfile='{_ff_path(font_path)}':" if font_path else ""

    clean_badge = (badge or "").strip()
    if clean_badge:
        b_esc = _escape_drawtext(clean_badge.upper())
        b_size = 34 if is_vert else 30
        b_y = int(h * 0.06)
        filters.append(
            f"drawtext={font_arg}text=' {b_esc} ':fontcolor=white:fontsize={b_size}:"
            f"box=1:boxcolor=0xDC2626@0.95:boxborderw=14:x={int(w * 0.06)}:y={b_y}"
        )

    clean_text = (text or "").strip()
    if with_text and clean_text:
        max_chars = 15 if is_vert else 20
        lines = textwrap.wrap(clean_text.upper(), width=max_chars)[:3]
        base_size = 82 if is_vert else 88

        # Gradient scrim halus bertingkat di bagian bawah untuk kontras teks maksimal
        for frac, alpha in ((0.46, 0.20), (0.56, 0.35), (0.66, 0.50), (0.76, 0.68)):
            y_scrim = int(h * frac)
            filters.append(f"drawbox=x=8:y={y_scrim}:w=iw-16:h=ih-{y_scrim}-8:color=black@{alpha:.2f}:t=fill")

        line_h = int(base_size * 1.16)
        total_h = line_h * len(lines)
        start_y = int((h * 0.78 if is_vert else h * 0.76) - total_h / 2)

        # Garis aksen amber-gold di atas headline hook
        bar_w = int(w * 0.22)
        bar_x = int((w - bar_w) / 2)
        bar_y = max(24, start_y - 24)
        filters.append(f"drawbox=x={bar_x}:y={bar_y}:w={bar_w}:h=7:color=0xFFD60A@0.95:t=fill")

        for idx, line in enumerate(lines):
            y_pos = start_y + idx * line_h
            esc = _escape_drawtext(line)
            # Two-tone high-CTR: baris pertama putih tajam, baris penekanan/terakhir kuning emas menyala
            is_punch = (len(lines) == 1) or (idx >= len(lines) - 1)
            fcolor = "0xFFD60A" if is_punch else "white"
            fsize = (base_size + 6) if is_punch else base_size
            filters.append(
                f"drawtext={font_arg}text='{esc}':fontcolor={fcolor}:fontsize={fsize}:"
                f"borderw=8:bordercolor=black:shadowcolor=black@0.85:shadowx=5:shadowy=5:"
                f"x=(w-text_w)/2:y={y_pos}"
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
