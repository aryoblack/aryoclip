"""AI Script Generator & 10 Narration Style Presets."""
from __future__ import annotations

import json
import re
from typing import Any

import ai_providers
import db
import keys

NARRATION_PRESETS: dict[str, dict[str, Any]] = {
    "Energetic": {
        "speaking_speed": 1.10,
        "emotional_tone": "enthusiastic",
        "sentence_structure": "Kalimat pendek, punchy, penuh energi, dan langsung ke inti.",
        "pause_s": 0.15,
        "expression_intensity": "high",
    },
    "Casual": {
        "speaking_speed": 1.00,
        "emotional_tone": "friendly",
        "sentence_structure": "Santai, conversational, seperti berbicara dengan teman.",
        "pause_s": 0.25,
        "expression_intensity": "medium",
    },
    "Cinematic": {
        "speaking_speed": 0.92,
        "emotional_tone": "epic",
        "sentence_structure": "Puitis, imajinatif, ritme tenang dan berwibawa.",
        "pause_s": 0.45,
        "expression_intensity": "high",
    },
    "Documentary": {
        "speaking_speed": 0.96,
        "emotional_tone": "informative",
        "sentence_structure": "Deskriptif, objektif, terstruktur, dan jelas.",
        "pause_s": 0.35,
        "expression_intensity": "medium",
    },
    "Professional": {
        "speaking_speed": 1.00,
        "emotional_tone": "confident",
        "sentence_structure": "Rapi, formal-modern, meyakinkan, dan ringkas.",
        "pause_s": 0.30,
        "expression_intensity": "medium",
    },
    "Funny": {
        "speaking_speed": 1.06,
        "emotional_tone": "playful",
        "sentence_structure": "Ringan, witty, menyelipkan observasi lucu yang relevan dengan visual.",
        "pause_s": 0.20,
        "expression_intensity": "high",
    },
    "Dramatic": {
        "speaking_speed": 0.94,
        "emotional_tone": "intense",
        "sentence_structure": "Penuh ketegangan, membangun klimaks antar adegan.",
        "pause_s": 0.40,
        "expression_intensity": "high",
    },
    "Storytelling": {
        "speaking_speed": 0.97,
        "emotional_tone": "warm",
        "sentence_structure": "Mengalir seperti cerita dengan awal, konflik/aksi, dan penutup.",
        "pause_s": 0.32,
        "expression_intensity": "medium",
    },
    "Gaming Commentary": {
        "speaking_speed": 1.12,
        "emotional_tone": "hyped",
        "sentence_structure": "Reaktif, cepat, fokus pada aksi dan momen krusial di layar.",
        "pause_s": 0.12,
        "expression_intensity": "high",
    },
    "Custom": {
        "speaking_speed": 1.00,
        "emotional_tone": "neutral",
        "sentence_structure": "Sesuaikan secara fleksibel dengan konteks dan gaya yang diminta pengguna.",
        "pause_s": 0.25,
        "expression_intensity": "medium",
    },
}


def list_presets() -> list[dict[str, Any]]:
    return [{"name": k, **v} for k, v in NARRATION_PRESETS.items()]


def get_preset(name: str) -> dict[str, Any]:
    return NARRATION_PRESETS.get(name) or NARRATION_PRESETS["Casual"]


def _parse_json(raw: str) -> dict[str, Any] | None:
    txt = (raw or "").strip()
    if txt.startswith("```"):
        txt = re.sub(r"^```(?:json)?\s*|\s*```$", "", txt, flags=re.DOTALL).strip()
    try:
        d = json.loads(txt)
        return d if isinstance(d, dict) else None
    except json.JSONDecodeError:
        m = re.search(r"\{.*\}", txt, flags=re.DOTALL)
        if m:
            try:
                d = json.loads(m.group(0))
                return d if isinstance(d, dict) else None
            except json.JSONDecodeError:
                return None
    return None


def generate_segmented_script(
    analysis_data: dict[str, Any],
    *,
    title: str = "",
    niche: str = "",
    language: str = "id",
    style_name: str = "Casual",
    custom_instruction: str = "",
    voice_profile_name: str = "",
) -> dict[str, Any]:
    """Buat naskah narasi tersegmentasi per scene berdasarkan hasil analisis video."""
    scenes = analysis_data.get("scenes") or []
    if not scenes:
        raise ValueError("Data analisis video belum memiliki scene")

    preset = get_preset(style_name)
    lang_name = "Bahasa Indonesia" if language == "id" else "English"
    # Estimasi kapasitas kata ~ 2.2 kata/detik * speaking_speed
    wps = 2.2 * float(preset["speaking_speed"])

    scene_specs = []
    for sc in scenes:
        dur = max(1.0, float(sc["end_time"]) - float(sc["start_time"]))
        max_words = max(4, round(dur * wps * 0.88))
        scene_specs.append({
            "index": sc["index"],
            "start_time": sc["start_time"],
            "end_time": sc["end_time"],
            "max_words": max_words,
            "scene_description": sc.get("scene_description", ""),
            "main_activity": sc.get("main_activity", ""),
            "important_event": sc.get("important_event", ""),
        })

    st = db.get_settings()
    provider_id = st.get("provider") or "groq"
    model = st.get("model") or "llama-3.3-70b-versatile"
    key = keys.get(provider_id)
    prov = ai_providers.get_provider(provider_id)

    sys_prompt = (
        f"Kamu adalah AI Scriptwriter profesional untuk Voice Over dalam {lang_name}. "
        f"Gaya narasi: {style_name} (tone: {preset['emotional_tone']}, "
        f"struktur: {preset['sentence_structure']}). "
        "Tulis naskah yang natural, kontekstual, tidak repetitif, mengikuti kejadian visual secara akurat, "
        "dan WAJIB mematuhi batas max_words per segmen agar tidak melebihi durasi scene."
    )
    user_prompt = (
        f"Judul: {title or '-'}\n"
        f"Niche: {niche or '-'}\n"
        f"Profil Suara: {voice_profile_name or 'Default'}\n"
        f"Instruksi tambahan: {custom_instruction or '-'}\n"
        f"Daftar scene:\n{json.dumps(scene_specs, ensure_ascii=False)}\n\n"
        "Kembalikan HANYA JSON valid:\n"
        '{"segments": [{"index": 0, "start_time": 0.0, "end_time": 5.0, '
        '"narration_text": "...", "emotion": "...", "speaking_instruction": "..."}]}'
    )

    ai_segs = None
    note = ""
    try:
        if key or prov.spec.key_optional:
            from proc import Job  # noqa: PLC0415

            raw = prov.chat(model, key, sys_prompt, user_prompt, Job(), json_mode=True)
            parsed = _parse_json(raw)
            if parsed and isinstance(parsed.get("segments"), list) and parsed["segments"]:
                ai_segs = parsed["segments"]
                note = f"Naskah dibuat oleh {prov.spec.label} ({model})."
    except Exception as exc:  # noqa: BLE001
        note = f"Fallback template dipakai ({exc.__class__.__name__})."

    segments: list[dict[str, Any]] = []
    for idx, sc in enumerate(scenes):
        item = (ai_segs[idx] if ai_segs and idx < len(ai_segs) else {}) or {}
        text = str(item.get("narration_text") or "").strip()
        if not text:
            text = str(sc.get("recommended_narration") or sc.get("scene_description") or "").strip()
        word_count = len(text.split())
        est_dur = round(max(0.8, word_count / max(1.2, wps)), 2)
        segments.append({
            "segment_index": idx,
            "start_time": float(sc["start_time"]),
            "end_time": float(sc["end_time"]),
            "scene_description": str(sc.get("scene_description") or ""),
            "narration_text": text,
            "emotion": str(item.get("emotion") or preset["emotional_tone"]),
            "speaking_instruction": str(item.get("speaking_instruction") or preset["sentence_structure"]),
            "estimated_duration_s": est_dur,
        })

    full_script = "\n".join(s["narration_text"] for s in segments if s["narration_text"])
    return {
        "full_script": full_script,
        "segments": segments,
        "preset": style_name,
        "note": note or "Naskah siap.",
    }


def condense_text_for_duration(
    text: str,
    target_duration_s: float,
    language: str = "id",
) -> str:
    """Ringkas naskah satu segmen agar pas dengan durasi scene."""
    max_words = max(3, int(target_duration_s * 2.0))
    words = (text or "").split()
    if len(words) <= max_words:
        return text

    st = db.get_settings()
    provider_id = st.get("provider") or "groq"
    model = st.get("model") or "llama-3.3-70b-versatile"
    key = keys.get(provider_id)
    prov = ai_providers.get_provider(provider_id)
    if key or prov.spec.key_optional:
        try:
            from proc import Job  # noqa: PLC0415

            lang_name = "Bahasa Indonesia" if language == "id" else "English"
            out = prov.chat(
                model,
                key,
                f"Ringkas kalimat narasi berikut dalam {lang_name} menjadi maksimal {max_words} kata tanpa menghilangkan makna inti. Balas hanya kalimat ringkasnya.",
                text,
                Job(),
                json_mode=False,
            )
            clean = " ".join((out or "").strip().split())
            if clean:
                return clean
        except Exception:  # noqa: BLE001
            pass

    return " ".join(words[:max_words]).rstrip(",;:") + "."
