"""Video Template Manager untuk AI Quote Video Generator (7 template bawaan terpisah dari renderer)."""
from __future__ import annotations

import json
from typing import Any

import db

DEFAULT_TEMPLATES: list[dict[str, Any]] = [
    {
        "id": "tpl-cinematic",
        "slug": "cinematic",
        "name": "Cinematic",
        "description": "Kontras film hangat, huruf tegas, dan gerak zoom lambat.",
        "config": {
            "bg_color": "#0A1214",
            "bg_accent": "#115E59",
            "overlay_opacity": 0.48,
            "blur": 0,
            "font_family": "Anton",
            "font_size": 78,
            "text_color": "#F8FAFC",
            "highlight_color": "#FACC15",
            "text_position": "center",
            "animation": "pop",
            "transition": "crossfade",
            "subtitle_style": "builtin-karaoke-emas",
            "music_volume": 0.16,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-minimalist",
        "slug": "minimalist",
        "name": "Minimalist",
        "description": "Bersih, lapang, tipografi rapi dengan fokus penuh pada pesan.",
        "config": {
            "bg_color": "#111517",
            "bg_accent": "#0F766E",
            "overlay_opacity": 0.38,
            "blur": 4,
            "font_family": "Poppins SemiBold",
            "font_size": 64,
            "text_color": "#FFFFFF",
            "highlight_color": "#14B8A6",
            "text_position": "center",
            "animation": "none",
            "transition": "fade",
            "subtitle_style": "builtin-putih-bersih",
            "music_volume": 0.14,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-dark-aesthetic",
        "slug": "dark-aesthetic",
        "name": "Dark Aesthetic",
        "description": "Nuansa gelap dramatis dengan aksen Deep Teal modern.",
        "config": {
            "bg_color": "#070C0C",
            "bg_accent": "#115E59",
            "overlay_opacity": 0.56,
            "blur": 6,
            "font_family": "Poppins ExtraBold",
            "font_size": 72,
            "text_color": "#F1F5F9",
            "highlight_color": "#2DD4BF",
            "text_position": "center",
            "animation": "pop",
            "transition": "crossfade",
            "subtitle_style": "builtin-studio-pill",
            "music_volume": 0.18,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-nature",
        "slug": "nature",
        "name": "Nature",
        "description": "Tenang, lembut, cocok untuk refleksi dan ketenangan.",
        "config": {
            "bg_color": "#0C1917",
            "bg_accent": "#15803D",
            "overlay_opacity": 0.35,
            "blur": 2,
            "font_family": "Poppins SemiBold",
            "font_size": 66,
            "text_color": "#F8FAFC",
            "highlight_color": "#86EFAC",
            "text_position": "center",
            "animation": "fade",
            "transition": "crossfade",
            "subtitle_style": "builtin-putih-bersih",
            "music_volume": 0.20,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-luxury",
        "slug": "luxury",
        "name": "Luxury",
        "description": "Elegan gelap dengan aksen emas untuk bisnis dan finansial.",
        "config": {
            "bg_color": "#09090B",
            "bg_accent": "#B45309",
            "overlay_opacity": 0.55,
            "blur": 4,
            "font_family": "Bebas Neue",
            "font_size": 88,
            "text_color": "#FAFAF9",
            "highlight_color": "#FBBF24",
            "text_position": "center",
            "animation": "pop",
            "transition": "fade",
            "subtitle_style": "builtin-tegas-kuning",
            "music_volume": 0.15,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-motivational",
        "slug": "motivational",
        "name": "Motivational",
        "description": "Teks besar berenergi tinggi untuk Reels & Shorts viral.",
        "config": {
            "bg_color": "#091514",
            "bg_accent": "#0D9488",
            "overlay_opacity": 0.50,
            "blur": 0,
            "font_family": "Archivo Black",
            "font_size": 80,
            "text_color": "#FFFFFF",
            "highlight_color": "#FACC15",
            "text_position": "center",
            "animation": "bounce",
            "transition": "crossfade",
            "subtitle_style": "builtin-karaoke-emas",
            "music_volume": 0.20,
            "voice_volume": 1.0,
        },
    },
    {
        "id": "tpl-emotional",
        "slug": "emotional",
        "name": "Emotional",
        "description": "Lembut, puitis, dan menyentuh untuk topik kehidupan & percintaan.",
        "config": {
            "bg_color": "#141013",
            "bg_accent": "#0F766E",
            "overlay_opacity": 0.45,
            "blur": 8,
            "font_family": "Poppins SemiBold",
            "font_size": 66,
            "text_color": "#F8FAFC",
            "highlight_color": "#5EEAD4",
            "text_position": "center",
            "animation": "fade",
            "transition": "crossfade",
            "subtitle_style": "builtin-studio-pill",
            "music_volume": 0.22,
            "voice_volume": 1.0,
        },
    },
]


def seed_templates() -> None:
    now = db.now()
    conn = db.conn()
    for tpl in DEFAULT_TEMPLATES:
        conn.execute(
            """INSERT INTO video_templates (id, name, slug, description, is_builtin, config_json, created_at, updated_at)
               VALUES (?,?,?,?,1,?,?,?)
               ON CONFLICT(id) DO UPDATE SET
                 name=excluded.name, description=excluded.description,
                 config_json=excluded.config_json, updated_at=excluded.updated_at""",
            (tpl["id"], tpl["name"], tpl["slug"], tpl["description"], json.dumps(tpl["config"]), now, now),
        )
    conn.commit()


def list_templates() -> list[dict[str, Any]]:
    seed_templates()
    rows = db.all_("SELECT * FROM video_templates ORDER BY is_builtin DESC, name ASC")
    for r in rows:
        try:
            r["config"] = json.loads(r.get("config_json") or "{}")
        except json.JSONDecodeError:
            r["config"] = {}
    return rows


def get_template(tid: str | None) -> dict[str, Any] | None:
    seed_templates()
    if not tid:
        return None
    r = db.one("SELECT * FROM video_templates WHERE id=? OR slug=?", (tid, tid))
    if r:
        try:
            r["config"] = json.loads(r.get("config_json") or "{}")
        except json.JSONDecodeError:
            r["config"] = {}
    return r
