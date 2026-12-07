"""Niche Management untuk AI Quote Video Generator (11 niche bawaan + CRUD kustom)."""
from __future__ import annotations

import re
from typing import Any

import db

DEFAULT_NICHES: list[dict[str, str]] = [
    {"slug": "motivasi", "name": "Motivasi", "tone": "inspirational", "default_template_id": "tpl-motivational", "default_visual_style": "warm_cinematic",
     "description": "Kutipan semangat hidup, konsistensi, dan pantang menyerah.",
     "writing_instructions": "Gunakan kalimat singkat yang menggugah, fokus pada tindakan nyata dan harapan."},
    {"slug": "bisnis", "name": "Bisnis", "tone": "authoritative", "default_template_id": "tpl-luxury", "default_visual_style": "executive_dark",
     "description": "Wawasan strategi bisnis, kepemimpinan, dan eksekusi.",
     "writing_instructions": "Fokus pada nilai praktis, pengambilan keputusan, dan ketekunan membangun usaha."},
    {"slug": "finansial", "name": "Finansial", "tone": "calm_educative", "default_template_id": "tpl-minimalist", "default_visual_style": "clean_slate",
     "description": "Literasi keuangan, kebiasaan menabung, dan manajemen risiko.",
     "writing_instructions": "Jelaskan prinsip finansial secara sederhana tanpa janji keuntungan instan."},
    {"slug": "percintaan", "name": "Percintaan", "tone": "emotional", "default_template_id": "tpl-emotional", "default_visual_style": "soft_sunset",
     "description": "Refleksi hubungan, komunikasi sehat, dan kedewasaan emosional.",
     "writing_instructions": "Gunakan bahasa yang hangat, empatik, dan menyentuh tanpa klise berlebihan."},
    {"slug": "islami", "name": "Islami", "tone": "peaceful", "default_template_id": "tpl-nature", "default_visual_style": "serene_teal",
     "description": "Nasihat ketenangan hati, syukur, sabar, dan ikhtiar.",
     "writing_instructions": "Gunakan bahasa santun dan menenangkan; hindari mengutip dalil tanpa referensi pasti."},
    {"slug": "self-improvement", "name": "Self Improvement", "tone": "practical", "default_template_id": "tpl-minimalist", "default_visual_style": "modern_teal",
     "description": "Kebiasaan harian, fokus, disiplin, dan pengembangan diri.",
     "writing_instructions": "Berikan sudut pandang segar tentang perbaikan diri 1% setiap hari."},
    {"slug": "gaming", "name": "Gaming", "tone": "energetic", "default_template_id": "tpl-dark-aesthetic", "default_visual_style": "neon_dark",
     "description": "Mentalitas pemain, kerja tim, dan pantang tilt.",
     "writing_instructions": "Gunakan gaya bahasa komunitas gamer yang ringkas dan berenergi."},
    {"slug": "kehidupan", "name": "Kehidupan", "tone": "reflective", "default_template_id": "tpl-cinematic", "default_visual_style": "film_grain",
     "description": "Renungan kehidupan sehari-hari, waktu, dan prioritas.",
     "writing_instructions": "Tuliskan kalimat reflektif yang dekat dengan pengalaman sehari-hari."},
    {"slug": "edukasi", "name": "Edukasi", "tone": "informative", "default_template_id": "tpl-minimalist", "default_visual_style": "clean_studio",
     "description": "Poin pembelajaran cepat dan pola pikir belajar seumur hidup.",
     "writing_instructions": "Padat, jelas, mudah diingat dalam satu tarikan napas."},
    {"slug": "fakta-unik", "name": "Fakta Unik", "tone": "curious", "default_template_id": "tpl-cinematic", "default_visual_style": "contrast_dark",
     "description": "Fakta menarik dan perspektif tak terduga yang memicu rasa ingin tahu.",
     "writing_instructions": "Mulai dengan hook fakta mengejutkan lalu simpulkan maknanya."},
    {"slug": "custom", "name": "Custom", "tone": "neutral", "default_template_id": "tpl-dark-aesthetic", "default_visual_style": "dark_minimal",
     "description": "Niche bebas sesuai topik pilihan pengguna.",
     "writing_instructions": "Sesuaikan gaya penulisan sepenuhnya dengan topik yang diberikan pengguna."},
]


def seed_niches() -> None:
    now = db.now()
    conn = db.conn()
    for item in DEFAULT_NICHES:
        nid = f"niche-{item['slug']}"
        conn.execute(
            """INSERT INTO niches (id, name, slug, description, language, tone, writing_instructions,
                                   default_template_id, default_visual_style, is_builtin, is_active, created_at, updated_at)
               VALUES (?,?,?,?, 'id', ?,?,?,?, 1, 1, ?, ?)
               ON CONFLICT(slug) DO UPDATE SET
                 name=excluded.name, description=excluded.description, tone=excluded.tone,
                 writing_instructions=excluded.writing_instructions,
                 default_template_id=excluded.default_template_id,
                 default_visual_style=excluded.default_visual_style,
                 updated_at=excluded.updated_at""",
            (
                nid, item["name"], item["slug"], item["description"], item["tone"],
                item["writing_instructions"], item["default_template_id"],
                item["default_visual_style"], now, now,
            ),
        )
    conn.commit()


def list_niches(include_inactive: bool = False) -> list[dict[str, Any]]:
    seed_niches()
    sql = "SELECT * FROM niches" + ("" if include_inactive else " WHERE is_active=1") + " ORDER BY is_builtin DESC, name ASC"
    return db.all_(sql)


def get_niche(nid: str) -> dict[str, Any] | None:
    seed_niches()
    return db.one("SELECT * FROM niches WHERE id=? OR slug=?", (nid, nid))


def create_niche(data: dict[str, Any]) -> dict[str, Any]:
    seed_niches()
    name = (data.get("name") or "").strip()
    if not name:
        raise ValueError("Nama niche wajib diisi")
    slug = re.sub(r"[^a-z0-9]+", "-", (data.get("slug") or name).lower()).strip("-") or "custom-niche"
    if db.one("SELECT 1 FROM niches WHERE slug=?", (slug,)):
        slug = f"{slug}-{db.new_id()[:4]}"
    nid = f"niche-{db.new_id()[:8]}"
    now = db.now()
    db.exec_(
        """INSERT INTO niches (id, name, slug, description, language, tone, writing_instructions,
                               default_template_id, default_visual_style, is_builtin, is_active, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,0,?,?,?)""",
        (
            nid,
            name[:60],
            slug,
            (data.get("description") or "").strip(),
            (data.get("language") or "id").strip(),
            (data.get("tone") or "inspirational").strip(),
            (data.get("writing_instructions") or "").strip(),
            data.get("default_template_id") or "tpl-dark-aesthetic",
            (data.get("default_visual_style") or "dark_minimal").strip(),
            1 if data.get("is_active", True) else 0,
            now,
            now,
        ),
    )
    return db.one("SELECT * FROM niches WHERE id=?", (nid,)) or {}


def update_niche(nid: str, data: dict[str, Any]) -> dict[str, Any]:
    cur = get_niche(nid)
    if not cur:
        raise KeyError("Niche tidak ditemukan")
    fields: dict[str, Any] = {}
    for k in ("name", "description", "language", "tone", "writing_instructions", "default_template_id", "default_visual_style"):
        if k in data and data[k] is not None:
            fields[k] = str(data[k]).strip()
    if "is_active" in data and data["is_active"] is not None:
        fields["is_active"] = 1 if data["is_active"] else 0
    if fields:
        db.update("niches", cur["id"], fields)
    return db.one("SELECT * FROM niches WHERE id=?", (cur["id"],)) or {}


def delete_niche(nid: str) -> None:
    cur = get_niche(nid)
    if not cur:
        raise KeyError("Niche tidak ditemukan")
    if cur.get("is_builtin"):
        raise ValueError("Niche bawaan tidak dapat dihapus")
    db.exec_("DELETE FROM niches WHERE id=?", (cur["id"],))
