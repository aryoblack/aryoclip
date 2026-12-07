"""AI Quote, Script, Storyboard & TTS Generator dengan validasi JSON + fallback lokal."""
from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

import ai_providers
import config
import db
import keys
import narrator
from quote_video.providers import LLMProvider, TTSProvider


def _extract_json_block(raw: str) -> Any:
    txt = (raw or "").strip()
    if txt.startswith("```"):
        lines = txt.splitlines()
        txt = "\n".join(lines[1:-1] if lines and lines[-1].strip().startswith("```") else lines[1:]).strip()
    return json.loads(txt)


class AryoQuoteLLMProvider(LLMProvider):
    """Implementasi LLMProvider memakai ai_providers.py + fallback non-cloud."""

    def _call_json(self, system: str, user: str, retries: int = 2) -> Any:
        st = db.get_settings()
        pid = st.get("provider") or "groq"
        model = st.get("model") or "llama-3.3-70b-versatile"
        key = keys.get(pid)
        prov = ai_providers.get_provider(pid)
        if not key and not prov.spec.key_optional:
            raise RuntimeError("API key AI belum diisi")

        from proc import Job  # noqa: PLC0415

        last_err = None
        for _ in range(max(1, retries)):
            try:
                raw = prov.chat(model, key, system, user, Job(), json_mode=True)
                return _extract_json_block(raw)
            except Exception as exc:  # noqa: BLE001
                last_err = exc
        raise RuntimeError(f"AI mengembalikan format tidak valid: {last_err}")

    def generate_quote(self, params: dict[str, Any]) -> list[dict[str, str]]:
        niche = params.get("niche_name") or "Motivasi"
        topic = (params.get("topic") or "").strip() or "konsistensi dan tindakan nyata"
        lang = params.get("language") or "id"
        tone = params.get("tone") or "inspirational"
        count = max(1, min(5, int(params.get("count") or 3)))
        audience = params.get("target_audience") or "kreator dan pekerja muda"
        instructions = params.get("writing_instructions") or ""

        sys_prompt = (
            "Balas hanya JSON valid berbentuk {\"variations\": [...]}. "
            "Setiap item memiliki kunci: quote, hook, supporting_message, closing_statement, suggested_title. "
            "Buat konten orisinal, natural, tidak mengulang kalimat generik, dan JANGAN menyebut nama tokoh tanpa sumber pasti."
        )
        user_prompt = (
            f"Niche: {niche}\nTopik: {topic}\nBahasa: {'Indonesia' if lang == 'id' else 'English'}\n"
            f"Tone: {tone}\nTarget audiens: {audience}\nJumlah variasi: {count}\nInstruksi: {instructions}"
        )
        try:
            data = self._call_json(sys_prompt, user_prompt, retries=2)
            items = data.get("variations") if isinstance(data, dict) else data
            if isinstance(items, list) and items:
                out = []
                for it in items[:count]:
                    if isinstance(it, dict) and it.get("quote"):
                        out.append({
                            "quote": str(it.get("quote") or "").strip(),
                            "hook": str(it.get("hook") or "").strip(),
                            "supporting_message": str(it.get("supporting_message") or "").strip(),
                            "closing_statement": str(it.get("closing_statement") or "").strip(),
                            "suggested_title": str(it.get("suggested_title") or topic)[:80],
                        })
                if out:
                    return out
        except Exception:  # noqa: BLE001
            pass

        # Fallback lokal (tetap berjalan tanpa AI cloud)
        return _local_quote_fallback(niche, topic, lang, count)

    def generate_script(self, params: dict[str, Any]) -> str:
        quote = (params.get("quote") or "").strip()
        dur = int(params.get("duration_s") or 30)
        lang = params.get("language") or "id"
        tone = params.get("tone") or "inspirational"
        target_words = max(18, min(140, round(dur * 2.1)))

        sys_prompt = (
            f"Tulis naskah voice-over singkat dalam {'Bahasa Indonesia' if lang == 'id' else 'English'} "
            f"sekitar {target_words} kata untuk video berdurasi {dur} detik. "
            "Balas JSON valid: {\"script\": \"...\"}."
        )
        user_prompt = f"Quote utama: {quote}\nTone: {tone}\nTopik: {params.get('topic') or ''}"
        try:
            data = self._call_json(sys_prompt, user_prompt, retries=2)
            if isinstance(data, dict) and data.get("script"):
                return str(data["script"]).strip()
        except Exception:  # noqa: BLE001
            pass

        if lang == "id":
            return f"{quote} Mulailah dari langkah kecil hari ini, karena konsistensi selalu mengalahkan keraguan."
        return f"{quote} Start with one focused step today, because consistency always outlasts doubt."

    def generate_storyboard(self, params: dict[str, Any]) -> list[dict[str, Any]]:
        dur = int(params.get("duration_s") or 30)
        num_scenes = max(2, min(6, int(params.get("num_scenes") or (3 if dur <= 30 else 4))))
        quote = (params.get("quote") or "").strip()
        script = (params.get("script") or "").strip() or self.generate_script(params)
        lang = params.get("language") or "id"

        sys_prompt = (
            "Balas hanya JSON valid berbentuk {\"scenes\": [...]}. "
            "Setiap scene memiliki: scene_number (int), duration (float), hook (str), quote_text (str), "
            "narration (str), subtitle (str), suggested_visual (str), text_animation (fade|pop|bounce), transition (crossfade|fade). "
            f"Total seluruh duration HARUS tepat {dur} detik."
        )
        user_prompt = (
            f"Durasi total: {dur} detik\nJumlah scene: {num_scenes}\nBahasa: {lang}\n"
            f"Quote: {quote}\nNaskah: {script}\nNiche: {params.get('niche_name') or ''}"
        )
        try:
            data = self._call_json(sys_prompt, user_prompt, retries=2)
            raw_scenes = data.get("scenes") if isinstance(data, dict) else data
            if isinstance(raw_scenes, list) and raw_scenes:
                return _normalize_scenes(raw_scenes, dur)
        except Exception:  # noqa: BLE001
            pass

        return _local_storyboard_fallback(quote, script, dur, num_scenes)


def _normalize_scenes(raw_scenes: list[dict[str, Any]], total_dur: int) -> list[dict[str, Any]]:
    scenes = []
    for idx, s in enumerate(raw_scenes, 1):
        if not isinstance(s, dict):
            continue
        scenes.append({
            "scene_number": idx,
            "duration": max(2.0, float(s.get("duration") or (total_dur / len(raw_scenes)))),
            "hook": str(s.get("hook") or "").strip(),
            "quote_text": str(s.get("quote_text") or "").strip(),
            "narration": str(s.get("narration") or "").strip(),
            "subtitle": str(s.get("subtitle") or s.get("narration") or "").strip(),
            "suggested_visual": str(s.get("suggested_visual") or "Dark minimalist motion background").strip(),
            "text_animation": s.get("text_animation") if s.get("text_animation") in ("fade", "pop", "bounce") else "pop",
            "transition": s.get("transition") if s.get("transition") in ("crossfade", "fade") else "crossfade",
        })
    if not scenes:
        raise ValueError("Storyboard kosong")
    cur_sum = sum(x["duration"] for x in scenes)
    scale = total_dur / cur_sum if cur_sum > 0 else 1.0
    running = 0.0
    for i, sc in enumerate(scenes):
        if i == len(scenes) - 1:
            sc["duration"] = round(max(1.0, total_dur - running), 2)
        else:
            sc["duration"] = round(max(1.5, sc["duration"] * scale), 2)
            running += sc["duration"]
    return scenes


def _local_quote_fallback(niche: str, topic: str, lang: str, count: int) -> list[dict[str, str]]:
    if lang == "en":
        base = [
            (f"Small daily progress in {topic} builds results others call luck.", "Stop waiting for perfect timing.", "Focus on what you can finish today.", "Save this reminder for tomorrow.", f"{niche}: {topic[:40]}"),
            (f"Discipline in {topic} matters most when motivation fades.", "Motivation starts the engine; habit keeps it moving.", "Keep showing up even on quiet days.", "One focused step today is enough.", f"Daily {niche} Mindset"),
            (f"Clarity in {topic} turns effort into real momentum.", "Busy does not always mean moving forward.", "Cut noise, keep the essential.", "Protect your focus every morning.", f"{topic[:40]} Focus"),
        ]
    else:
        base = [
            (f"Langkah kecil yang konsisten pada {topic} selalu mengalahkan rencana besar yang terus ditunda.", "Berhenti menunggu waktu sempurna.", "Fokus pada satu hal yang bisa diselesaikan hari ini.", "Simpan pengingat ini untuk esok hari.", f"{niche}: {topic[:40]}"),
            (f"Disiplin dalam {topic} paling diuji justru saat semangat sedang turun.", "Semangat hanya menyalakan mesin, kebiasaan yang menjaganya tetap jalan.", "Tetap melangkah meski progres terasa pelan.", "Satu langkah nyata hari ini sudah cukup.", f"Pola Pikir {niche}"),
            (f"Kejelasan tujuan di {topic} mengubah kerja keras menjadi hasil nyata.", "Sibuk setiap hari belum tentu berarti maju.", "Kurangi distraksi, fokus pada hal paling berdampak.", "Jaga konsistensi mulai dari sekarang.", f"Fokus {topic[:40]}"),
        ]
    out = []
    for q, h, sup, cls, title in base[:count]:
        out.append({
            "quote": q,
            "hook": h,
            "supporting_message": sup,
            "closing_statement": cls,
            "suggested_title": title,
        })
    return out


def _local_storyboard_fallback(quote: str, script: str, dur: int, num_scenes: int) -> list[dict[str, Any]]:
    words = [w for w in script.split() if w.strip()]
    chunk = max(1, (len(words) + num_scenes - 1) // num_scenes)
    per_d = round(dur / num_scenes, 2)
    scenes = []
    for i in range(num_scenes):
        part = " ".join(words[i * chunk:(i + 1) * chunk]).strip() or quote
        d = round(dur - per_d * (num_scenes - 1), 2) if i == num_scenes - 1 else per_d
        scenes.append({
            "scene_number": i + 1,
            "duration": max(1.5, d),
            "hook": part if i == 0 else "",
            "quote_text": quote if i in (0, 1) else part,
            "narration": part,
            "subtitle": part,
            "suggested_visual": "Latar studio gelap dengan gerakan zoom halus",
            "text_animation": "pop" if i == 0 else "fade",
            "transition": "crossfade",
        })
    return scenes


class AryoQuoteTTSProvider(TTSProvider):
    """Implementasi TTSProvider memakai narrator.py + kontrol kecepatan FFmpeg atempo."""

    def list_voices(self) -> list[dict[str, str]]:
        return narrator.list_tts_voices()

    def _apply_speed(self, audio_path: Path, speed: float) -> Path:
        spd = max(0.7, min(1.5, float(speed or 1.0)))
        if abs(spd - 1.0) < 0.03:
            return audio_path
        out = audio_path.with_name(f"{audio_path.stem}_spd.wav")
        cmd = [
            str(config.FFMPEG), "-y", "-i", str(audio_path),
            "-filter:a", f"atempo={spd:.2f}",
            str(out),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        return out if proc.returncode == 0 and out.is_file() else audio_path

    def generate_audio(self, text: str, out_dir: Path, language: str = "id", voice: str | None = None, speed: float = 1.0) -> Path:
        raw = narrator.synthesize_tts(text, out_dir, language=language, voice=voice)
        return self._apply_speed(raw, speed)

    def preview_voice(self, text: str, out_dir: Path, language: str = "id", voice: str | None = None, speed: float = 1.0) -> Path:
        sample = " ".join((text or "").split()[:25]) or (
            "Halo, ini contoh suara untuk AI Quote Video di AryoClip."
            if language == "id"
            else "Hello, this is a voice preview for AryoClip Quote Video."
        )
        return self.generate_audio(sample, out_dir, language=language, voice=voice, speed=speed)
