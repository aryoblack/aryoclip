"""Visual Asset Manager untuk AI Quote Video Generator."""
from __future__ import annotations

import base64
import json
import subprocess
from pathlib import Path
from typing import Any

import httpx

import config
import db
import keys
from quote_video.providers import VisualProvider

ALLOWED_IMAGE_EXTS = {".jpg", ".jpeg", ".png", ".webp"}
ALLOWED_VIDEO_EXTS = {".mp4"}
ALLOWED_AUDIO_EXTS = {".mp3", ".wav", ".m4a"}

# Profil karakter visual per niche (palet warna, atmosfer, dan prompt AI)
NICHE_VISUAL_PROFILES: dict[str, dict[str, str]] = {
    "motivasi": {
        "bg": "160B06", "accent": "D97706", "glow": "F59E0B", "motion": "sunrise",
        "prompt": "Warm golden sunrise over misty mountain peaks, inspirational cinematic atmosphere, vertical 9:16, no text",
    },
    "bisnis": {
        "bg": "090E1A", "accent": "1E3A5F", "glow": "C9A227", "motion": "executive",
        "prompt": "Sleek dark executive glass skyscraper skyline at twilight with subtle gold light reflections, vertical 9:16, no text",
    },
    "finansial": {
        "bg": "061512", "accent": "0F766E", "glow": "34D399", "motion": "calm",
        "prompt": "Minimalist emerald and dark slate abstract architectural light lines, calm wealth aesthetic, vertical 9:16, no text",
    },
    "percintaan": {
        "bg": "1A0B14", "accent": "9D174D", "glow": "FB7185", "motion": "dreamy",
        "prompt": "Soft dreamy sunset bokeh lights in warm rose and deep plum tones, romantic atmosphere, vertical 9:16, no text",
    },
    "islami": {
        "bg": "051917", "accent": "0D9488", "glow": "EAB308", "motion": "serene",
        "prompt": "Serene deep teal night sky with soft warm lantern-like golden ambient glow, peaceful geometric mood, vertical 9:16, no text",
    },
    "self-improvement": {
        "bg": "09151B", "accent": "0284C7", "glow": "2DD4BF", "motion": "calm",
        "prompt": "Clean modern cyan and deep slate minimalist studio light gradient, focused morning clarity, vertical 9:16, no text",
    },
    "gaming": {
        "bg": "0B061A", "accent": "7C3AED", "glow": "06B6D4", "motion": "neon",
        "prompt": "Cyberpunk neon violet and electric cyan abstract studio glow, futuristic gaming backdrop, vertical 9:16, no text",
    },
    "kehidupan": {
        "bg": "14110E", "accent": "57534E", "glow": "D6D3D1", "motion": "film",
        "prompt": "Warm nostalgic 35mm film aesthetic, soft rain bokeh on dark window at dusk, reflective mood, vertical 9:16, no text",
    },
    "edukasi": {
        "bg": "0B1120", "accent": "1D4ED8", "glow": "60A5FA", "motion": "calm",
        "prompt": "Clean studio deep indigo and soft blue abstract gradient, clear modern educational aesthetic, vertical 9:16, no text",
    },
    "fakta-unik": {
        "bg": "0F0718", "accent": "7E22CE", "glow": "FBBF24", "motion": "neon",
        "prompt": "Mysterious deep cosmic purple nebula with subtle golden stardust, curious documentary mood, vertical 9:16, no text",
    },
    "custom": {
        "bg": "0A1716", "accent": "115E59", "glow": "2DD4BF", "motion": "calm",
        "prompt": "Dark minimalist teal studio gradient background with soft ambient lighting, vertical 9:16, no text",
    },
}


def profile_for_niche(niche: dict[str, Any] | None) -> dict[str, str]:
    slug = ((niche or {}).get("slug") or "custom").lower()
    if slug in NICHE_VISUAL_PROFILES:
        return NICHE_VISUAL_PROFILES[slug]
    style = ((niche or {}).get("default_visual_style") or "").lower()
    if "neon" in style:
        return NICHE_VISUAL_PROFILES["gaming"]
    if "sunset" in style or "emotional" in style:
        return NICHE_VISUAL_PROFILES["percintaan"]
    if "warm" in style:
        return NICHE_VISUAL_PROFILES["motivasi"]
    if "executive" in style or "luxury" in style:
        return NICHE_VISUAL_PROFILES["bisnis"]
    if "teal" in style:
        return NICHE_VISUAL_PROFILES["islami"]
    return NICHE_VISUAL_PROFILES["custom"]


def assets_root() -> Path:
    d = config.DATA / "quote_assets"
    d.mkdir(parents=True, exist_ok=True)
    return d


def detect_media_type(path: Path) -> str:
    ext = path.suffix.lower()
    if ext in ALLOWED_IMAGE_EXTS:
        return "image"
    if ext in ALLOWED_VIDEO_EXTS:
        return "video"
    if ext in ALLOWED_AUDIO_EXTS:
        return "audio"
    raise ValueError(f"Ekstensi file tidak didukung: {ext}")


class LocalVisualAssetManager(VisualProvider):
    """Mengelola aset visual & audio lokal beserta metadata lisensi."""

    def register_local_file(
        self,
        file_path: Path,
        name: str | None = None,
        source_type: str = "upload",
        provider: str = "local",
        license_status: str = "unverified",
        attribution: str = "",
        copy_to_library: bool = True,
        extra_metadata: dict[str, Any] | None = None,
    ) -> dict[str, Any]:
        src = Path(file_path)
        if not src.is_file():
            raise FileNotFoundError(f"File aset tidak ditemukan: {src}")
        media_type = detect_media_type(src)
        aid = db.new_id()[:10]
        target = src
        if copy_to_library:
            safe_stem = "".join(ch if ch.isalnum() or ch in ("-", "_") else "_" for ch in src.stem)[:40] or "asset"
            target = assets_root() / f"{safe_stem}_{aid}{src.suffix.lower()}"
            target.write_bytes(src.read_bytes())

        lic = license_status if license_status in ("verified", "unverified", "cc_by") else "unverified"
        meta: dict[str, Any] = {"size_bytes": target.stat().st_size, "ext": target.suffix.lower()}
        if extra_metadata:
            meta.update(extra_metadata)
        now = db.now()
        db.exec_(
            """INSERT INTO media_assets (id, name, media_type, file_path, source_type, provider,
                                         license_status, attribution, metadata_json, created_at)
               VALUES (?,?,?,?,?,?,?,?,?,?)""",
            (
                aid,
                (name or src.name)[:100],
                media_type,
                str(target),
                source_type,
                provider,
                lic,
                (attribution or "").strip(),
                json.dumps(meta),
                now,
            ),
        )
        return self.get_asset_metadata(aid) or {}

    def list_assets(self, media_type: str | None = None) -> list[dict[str, Any]]:
        if media_type:
            rows = db.all_("SELECT * FROM media_assets WHERE media_type=? ORDER BY created_at DESC", (media_type,))
        else:
            rows = db.all_("SELECT * FROM media_assets ORDER BY created_at DESC")
        for r in rows:
            try:
                r["metadata"] = json.loads(r.get("metadata_json") or "{}")
            except json.JSONDecodeError:
                r["metadata"] = {}
        return rows

    def search_assets(self, query: str, media_type: str = "image") -> list[dict[str, Any]]:
        q = f"%{(query or '').strip()}%"
        rows = db.all_(
            "SELECT * FROM media_assets WHERE media_type=? AND name LIKE ? ORDER BY created_at DESC LIMIT 30",
            (media_type, q),
        )
        return rows

    def _try_openai_image(self, prompt: str, out_path: Path, size: str = "1024x1792") -> bool:
        key = keys.get("openai")
        if not key:
            return False
        try:
            with httpx.Client(timeout=60) as client:
                r = client.post(
                    "https://api.openai.com/v1/images/generations",
                    headers={"Authorization": f"Bearer {key}"},
                    json={"model": "dall-e-3", "prompt": prompt, "n": 1, "size": size, "response_format": "b64_json"},
                )
            if r.status_code == 200:
                b64 = (r.json().get("data") or [{}])[0].get("b64_json")
                if b64:
                    out_path.parent.mkdir(parents=True, exist_ok=True)
                    out_path.write_bytes(base64.b64decode(b64))
                    return out_path.is_file() and out_path.stat().st_size > 1024
        except Exception:  # noqa: BLE001
            pass
        return False

    def generate_image(
        self,
        prompt: str,
        out_path: Path,
        bg_hex: str = "0A1716",
        accent_hex: str = "115E59",
        glow_hex: str = "2DD4BF",
        width: int = 1080,
        height: int = 1920,
        motion: str = "calm",
        use_ai: bool = False,
    ) -> Path:
        """Buat gambar background sesuai karakter niche (OpenAI DALL-E opsional + fallback studio FFmpeg lokal)."""
        out_path.parent.mkdir(parents=True, exist_ok=True)
        if use_ai:
            ai_size = "1024x1792" if height > width else ("1792x1024" if width > height else "1024x1024")
            if self._try_openai_image(prompt, out_path, size=ai_size):
                return out_path

        bg = bg_hex.lstrip("#")
        acc = accent_hex.lstrip("#")
        glw = glow_hex.lstrip("#")
        # Multi-layer studio gradient + glow + vignette (+ grain halus untuk nuansa film)
        vf = (
            f"drawbox=x=0:y=0:w={width}:h={int(height * 0.52)}:color=0x{acc}@0.42:t=fill,"
            f"drawbox=x={int(width * 0.12)}:y={int(height * 0.18)}:w={int(width * 0.76)}:h={int(height * 0.34)}:color=0x{glw}@0.28:t=fill,"
            f"gblur=sigma=85,"
            f"vignette=PI/4"
        )
        if motion in ("film", "sunrise"):
            vf += ",noise=alls=6:allf=t"
        cmd = [
            str(config.FFMPEG), "-y",
            "-f", "lavfi",
            "-i", f"color=c=0x{bg}:s={width}x{height}:d=1",
            "-vf", vf,
            "-frames:v", "1",
            str(out_path),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
        if proc.returncode != 0 or not out_path.is_file():
            raise RuntimeError(f"Gagal membuat gambar background: {proc.stderr[-200:]}")
        return out_path

    def generate_video(
        self,
        out_path: Path,
        bg_hex: str = "0A1716",
        accent_hex: str = "115E59",
        glow_hex: str = "2DD4BF",
        width: int = 1080,
        height: int = 1920,
        duration_s: int = 8,
        motion: str = "calm",
    ) -> Path:
        """Buat video motion background MP4 loopable sesuai karakter niche via FFmpeg (100% lokal)."""
        out_path.parent.mkdir(parents=True, exist_ok=True)
        dur = max(4, min(30, int(duration_s)))
        bg = bg_hex.lstrip("#")
        acc = accent_hex.lstrip("#")
        glw = glow_hex.lstrip("#")

        # Render di setengah resolusi untuk kecepatan tinggi lalu upscale bilinear ke target
        rw, rh = max(360, width // 2), max(640, height // 2)
        frames = dur * 24
        if motion == "neon":
            anim = f"hue=H=2*PI*t/{dur}:s=1.25,drawbox=x=0:y='ih*0.35+ih*0.18*sin(t*1.6)':w=iw:h=ih*0.22:color=0x{glw}@0.30:t=fill"
        elif motion in ("sunrise", "dreamy"):
            anim = f"drawbox=x='iw*0.15+iw*0.08*sin(t*0.7)':y='ih*0.20+ih*0.10*cos(t*0.5)':w=iw*0.7:h=ih*0.38:color=0x{glw}@0.32:t=fill"
        elif motion == "executive":
            anim = f"drawbox=x='iw*0.05+iw*0.06*sin(t*0.5)':y=0:w=iw*0.35:h=ih:color=0x{glw}@0.18:t=fill"
        else:
            anim = f"drawbox=x=0:y='ih*0.15+ih*0.08*sin(t*0.6)':w=iw:h=ih*0.42:color=0x{glw}@0.26:t=fill"

        vf = (
            f"drawbox=x=0:y=0:w={rw}:h={int(rh * 0.55)}:color=0x{acc}@0.42:t=fill,"
            f"{anim},"
            f"gblur=sigma=45,"
            f"zoompan=z='1.02+0.04*sin(on/{max(24, frames)}*PI)':d=1:s={rw}x{rh}:fps=24,"
            f"scale={width}:{height}:flags=bilinear,"
            f"vignette=PI/4"
        )
        if motion == "film":
            vf += ",noise=alls=7:allf=t"

        cmd = [
            str(config.FFMPEG), "-y",
            "-f", "lavfi",
            "-i", f"color=c=0x{bg}:s={rw}x{rh}:r=24:d={dur}",
            "-vf", vf,
            "-t", str(dur),
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "22", "-pix_fmt", "yuv420p",
            "-movflags", "+faststart",
            str(out_path),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=90)
        if proc.returncode != 0 or not out_path.is_file():
            raise RuntimeError(f"Gagal membuat video background: {proc.stderr[-250:]}")
        return out_path

    def generate_niche_visual(
        self,
        niche: dict[str, Any] | None,
        media_type: str = "image",
        topic: str = "",
        resolution: str = "1080x1920",
        duration_s: int = 8,
        use_ai: bool = True,
    ) -> dict[str, Any]:
        """Generate otomatis gambar atau video sesuai karakter niche dan simpan ke Media Library."""
        prof = profile_for_niche(niche)
        niche_name = (niche or {}).get("name") or "Custom"
        slug = (niche or {}).get("slug") or "custom"
        try:
            w_str, h_str = resolution.lower().split("x")
            width, height = int(w_str), int(h_str)
        except Exception:
            width, height = 1080, 1920

        aid = db.new_id()[:8]
        topic_hint = (topic or "").strip()
        prompt = prof["prompt"] + (f", theme: {topic_hint}" if topic_hint else "")

        if media_type == "video":
            out_path = assets_root() / f"niche_{slug}_{aid}.mp4"
            self.generate_video(
                out_path,
                bg_hex=prof["bg"],
                accent_hex=prof["accent"],
                glow_hex=prof["glow"],
                width=width,
                height=height,
                duration_s=duration_s,
                motion=prof["motion"],
            )
            provider_name = "aryoclip-niche-video"
            src_type = "ai_generated"
            label = f"Video {niche_name}" + (f" ({topic_hint[:28]})" if topic_hint else " (Otomatis)")
        else:
            out_path = assets_root() / f"niche_{slug}_{aid}.png"
            used_openai = False
            if use_ai and keys.get("openai"):
                used_openai = self._try_openai_image(
                    prompt,
                    out_path,
                    size="1024x1792" if height > width else ("1792x1024" if width > height else "1024x1024"),
                )
            if not used_openai:
                self.generate_image(
                    prompt,
                    out_path,
                    bg_hex=prof["bg"],
                    accent_hex=prof["accent"],
                    glow_hex=prof["glow"],
                    width=width,
                    height=height,
                    motion=prof["motion"],
                    use_ai=False,
                )
            provider_name = "openai-dalle3" if used_openai else "aryoclip-niche-studio"
            src_type = "ai_generated"
            label = f"Gambar {niche_name}" + (f" ({topic_hint[:28]})" if topic_hint else " (Otomatis)")

        return self.register_local_file(
            out_path,
            name=label,
            source_type=src_type,
            provider=provider_name,
            license_status="verified",
            attribution=f"Generated for niche {niche_name}",
            copy_to_library=False,
            extra_metadata={"niche_slug": slug, "motion": prof["motion"], "prompt": prompt},
        )

    def get_asset_metadata(self, asset_id: str) -> dict[str, Any] | None:
        r = db.one("SELECT * FROM media_assets WHERE id=?", (asset_id,))
        if r:
            try:
                r["metadata"] = json.loads(r.get("metadata_json") or "{}")
            except json.JSONDecodeError:
                r["metadata"] = {}
        return r

    def delete_asset(self, asset_id: str) -> None:
        r = self.get_asset_metadata(asset_id)
        if not r:
            raise KeyError("Aset tidak ditemukan")
        db.exec_("DELETE FROM media_assets WHERE id=?", (asset_id,))
        p = Path(r.get("file_path") or "")
        try:
            if p.is_file() and p.resolve().parent == assets_root().resolve():
                p.unlink(missing_ok=True)
        except OSError:
            pass
