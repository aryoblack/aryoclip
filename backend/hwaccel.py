"""Deteksi hardware encoder H.264 (NVENC / QSV / AMF / VideoToolbox) dengan fallback aman ke CPU (libx264)."""
import subprocess
import sys
import threading

from config import FFMPEG, NO_WINDOW

ENCODERS = {
    "nvenc": {
        "codec": "h264_nvenc",
        "label": "NVIDIA NVENC",
        "args": ["-c:v", "h264_nvenc", "-preset", "p4", "-cq", "20", "-pix_fmt", "yuv420p"],
    },
    "qsv": {
        "codec": "h264_qsv",
        "label": "Intel QuickSync (QSV)",
        "args": ["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "20", "-pix_fmt", "yuv420p"],
    },
    "amf": {
        "codec": "h264_amf",
        "label": "AMD AMF",
        "args": ["-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "20", "-qp_p", "20", "-pix_fmt", "yuv420p"],
    },
    "videotoolbox": {
        "codec": "h264_videotoolbox",
        "label": "Apple VideoToolbox",
        "args": ["-c:v", "h264_videotoolbox", "-q:v", "65", "-pix_fmt", "yuv420p"],
    },
    "cpu": {
        "codec": "libx264",
        "label": "CPU (libx264)",
        "args": ["-c:v", "libx264", "-preset", "veryfast", "-crf", "19", "-pix_fmt", "yuv420p"],
    },
}

_lock = threading.Lock()
_cache: dict | None = None


def _platform_candidates() -> tuple[str, ...]:
    if sys.platform == "darwin":
        return ("videotoolbox",)
    if sys.platform == "win32":
        return ("nvenc", "qsv", "amf")
    return ("nvenc", "qsv")


def _probe_encoder(name: str) -> bool:
    spec = ENCODERS.get(name)
    if not spec:
        return False
    cmd = [
        str(FFMPEG), "-hide_banner", "-loglevel", "error",
        "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.1",
        "-frames:v", "1", *spec["args"], "-f", "null", "-",
    ]
    try:
        r = subprocess.run(
            cmd,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=6,
            creationflags=NO_WINDOW,
        )
        return r.returncode == 0
    except Exception:  # noqa: BLE001
        return False


def detect_encoders(force: bool = False) -> dict:
    """Deteksi encoder hardware yang benar-benar bisa dipakai di mesin ini (di-cache)."""
    global _cache
    with _lock:
        if _cache is not None and not force:
            return dict(_cache)
        avail = [name for name in _platform_candidates() if _probe_encoder(name)]
        preferred = avail[0] if avail else "cpu"
        _cache = {
            "available": avail,
            "preferred": preferred,
            "preferred_label": ENCODERS[preferred]["label"],
            "labels": {k: v["label"] for k, v in ENCODERS.items()},
        }
        return dict(_cache)


def encoder_args(mode: str | None = "auto") -> tuple[str, list[str]]:
    """Kembalikan (encoder_id, daftar_argumen_ffmpeg) sesuai pilihan user atau auto."""
    m = (mode or "auto").strip().lower()
    if m == "cpu":
        return "cpu", list(ENCODERS["cpu"]["args"])
    info = detect_encoders()
    if m == "auto":
        chosen = info["preferred"]
    elif m in info["available"]:
        chosen = m
    else:
        chosen = "cpu"
    return chosen, list(ENCODERS[chosen]["args"])
