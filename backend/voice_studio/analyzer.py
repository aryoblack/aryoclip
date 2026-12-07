"""Video Analysis Engine: Metadata, Scene Detection, Intelligent Frame Sampling, ASR & Vision AI."""
from __future__ import annotations

import base64
import json
import re
import subprocess
import tempfile
from pathlib import Path
from typing import Any

import httpx

import ai_providers
import config
import db
import keys


def probe_video_metadata(video_path: Path) -> dict[str, Any]:
    if not video_path.is_file():
        raise FileNotFoundError(f"Video tidak ditemukan: {video_path}")
    cmd = [
        str(config.FFPROBE),
        "-v", "error",
        "-show_entries", "format=duration:stream=index,codec_type,codec_name,width,height,r_frame_rate",
        "-of", "json",
        str(video_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=25)
    if proc.returncode != 0:
        raise RuntimeError(f"ffprobe gagal membaca video: {proc.stderr[-250:]}")
    info = json.loads(proc.stdout or "{}")
    streams = info.get("streams") or []
    v = next((s for s in streams if s.get("codec_type") == "video"), None)
    a = next((s for s in streams if s.get("codec_type") == "audio"), None)
    if v is None:
        raise ValueError("File tidak memiliki stream video")
    num, den = (v.get("r_frame_rate") or "30/1").split("/")
    fps = float(num) / float(den or 1)
    dur = float((info.get("format") or {}).get("duration") or 0)
    if dur <= 0:
        raise ValueError("Durasi video tidak valid")
    return {
        "duration_s": round(dur, 2),
        "width": int(v.get("width") or 0),
        "height": int(v.get("height") or 0),
        "fps": round(fps, 2),
        "has_audio": a is not None,
        "audio_codec": a.get("codec_name") if a else "",
    }


def detect_scenes(video_path: Path, duration_s: float, max_scenes: int = 12) -> list[dict[str, float]]:
    """Deteksi pergantian scene dengan FFmpeg + intelligent fallback untuk rekaman layar/smooth."""
    dur = max(1.0, float(duration_s))
    cuts: list[float] = [0.0]

    # Untuk video panjang, batasi fps analisis scene agar cepat
    vf = "fps=2,select='gt(scene,0.28)',showinfo" if dur > 30 else "select='gt(scene,0.28)',showinfo"
    cmd = [
        str(config.FFMPEG), "-hide_banner",
        "-i", str(video_path),
        "-vf", vf,
        "-f", "null", "-",
    ]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=config.NO_WINDOW, timeout=60)
        for m in re.finditer(r"pts_time:([\d.]+)", proc.stderr or ""):
            t = float(m.group(1))
            if 1.5 < t < dur - 1.5:
                if t - cuts[-1] >= 2.5:
                    cuts.append(round(t, 2))
    except Exception:  # noqa: BLE001
        pass

    cuts.append(round(dur, 2))

    # Jika terlalu sedikit scene (mis. screen recording halus), bagi merata
    target_min = 3 if dur >= 12 else (2 if dur >= 5 else 1)
    if len(cuts) - 1 < target_min:
        n = min(max_scenes, max(target_min, round(dur / 8.0)))
        cuts = [round(dur * i / n, 2) for i in range(n + 1)]

    # Jika terlalu banyak scene, gabungkan yang paling pendek hingga <= max_scenes
    while len(cuts) - 1 > max_scenes:
        spans = [(cuts[i + 1] - cuts[i], i) for i in range(len(cuts) - 1)]
        _, min_idx = min(spans)
        # Hapus batas tengah segmen terpendek
        drop_idx = min_idx + 1 if min_idx + 1 < len(cuts) - 1 else min_idx
        if 0 < drop_idx < len(cuts) - 1:
            cuts.pop(drop_idx)
        else:
            break

    scenes: list[dict[str, float]] = []
    for i in range(len(cuts) - 1):
        s, e = cuts[i], cuts[i + 1]
        if e - s < 0.4:
            continue
        scenes.append({"index": i, "start_time": round(s, 2), "end_time": round(e, 2)})
    if not scenes:
        scenes = [{"index": 0, "start_time": 0.0, "end_time": round(dur, 2)}]
    return scenes


def extract_scene_frames(video_path: Path, scenes: list[dict[str, float]]) -> list[dict[str, Any]]:
    """Ekstrak 1 frame representatif (titik tengah) per scene."""
    out: list[dict[str, Any]] = []
    with tempfile.TemporaryDirectory(prefix="aryoclip-vs-kf-") as td:
        for sc in scenes:
            mid = max(0.1, (sc["start_time"] + sc["end_time"]) / 2.0)
            jpg = Path(td) / f"sc_{sc['index']:02d}.jpg"
            cmd = [
                str(config.FFMPEG), "-y",
                "-ss", f"{mid:.3f}",
                "-i", str(video_path),
                "-vf", "scale=768:-2",
                "-frames:v", "1", "-q:v", "4",
                str(jpg),
            ]
            subprocess.run(cmd, capture_output=True, creationflags=config.NO_WINDOW, timeout=20)
            b64 = base64.b64encode(jpg.read_bytes()).decode("ascii") if jpg.is_file() else ""
            out.append({**sc, "sample_ts": round(mid, 2), "frame_b64": b64})
    return out


def inspect_existing_audio(video_path: Path, duration_s: float, language: str = "id") -> str:
    """Jika video punya audio, coba transkrip ringkas lewat ASR (offline/Groq) tanpa memblokir bila gagal."""
    try:
        from proc import Job  # noqa: PLC0415
        import whisper_local  # noqa: PLC0415

        st = db.get_settings()
        w_model = st.get("whisper_model") or "small"
        if whisper_local.installed(w_model):
            tr = whisper_local.transcribe_offline(video_path, duration_s, w_model, language, Job(), lambda *a, **k: None)
            segs = tr.get("segments") or []
            return " ".join((s.get("text") or "").strip() for s in segs)[:1500]
    except Exception:  # noqa: BLE001
        pass

    try:
        key = keys.get("groq")
        if key:
            from proc import Job  # noqa: PLC0415
            from transcribe import transcribe_online  # noqa: PLC0415

            with tempfile.TemporaryDirectory(prefix="aryoclip-asr-") as td:
                tr = transcribe_online(video_path, min(duration_s, 180.0), Path(td), key, language, Job(), lambda *a, **k: None)
                segs = tr.get("segments") or []
                return " ".join((s.get("text") or "").strip() for s in segs)[:1500]
    except Exception:  # noqa: BLE001
        pass
    return ""


def _parse_json_payload(raw_text: str) -> dict[str, Any] | None:
    txt = (raw_text or "").strip()
    if not txt:
        return None
    if txt.startswith("```"):
        txt = re.sub(r"^```(?:json)?\s*|\s*```$", "", txt, flags=re.DOTALL).strip()
    try:
        data = json.loads(txt)
        return data if isinstance(data, dict) else None
    except json.JSONDecodeError:
        m = re.search(r"\{.*\}", txt, flags=re.DOTALL)
        if m:
            try:
                data = json.loads(m.group(0))
                return data if isinstance(data, dict) else None
            except json.JSONDecodeError:
                return None
    return None


def _call_vision_scenes(
    frames: list[dict[str, Any]],
    language: str,
    topic_hint: str,
    existing_asr: str,
) -> tuple[list[dict[str, Any]] | None, bool, str]:
    st = db.get_settings()
    provider_id = st.get("provider") or "groq"
    model = st.get("model") or "llama-3.3-70b-versatile"
    key = keys.get(provider_id)
    prov = ai_providers.get_provider(provider_id)

    if not key and not prov.spec.key_optional:
        return None, False, f"API key {prov.spec.label} belum diisi."

    lang_name = "Bahasa Indonesia" if language == "id" else "English"
    valid_frames = [f for f in frames if f.get("frame_b64")]
    if not valid_frames:
        return None, False, "Tidak ada frame yang berhasil diekstrak."

    scene_lines = "\n".join(
        f"- Scene {f['index'] + 1}: {f['start_time']:.2f}s - {f['end_time']:.2f}s (frame diambil di {f['sample_ts']:.2f}s)"
        for f in valid_frames
    )
    asr_note = f"\nTranskrip audio asli video (referensi): {existing_asr}" if existing_asr else ""
    hint_note = f"\nKonteks pengguna: {topic_hint}" if topic_hint.strip() else ""

    prompt = (
        f"Analisis {len(valid_frames)} frame video berikut secara kronologis dalam {lang_name}.\n"
        "ATURAN KETAT: Hanya deskripsikan hal yang BENAR-BENAR terlihat pada gambar. "
        "Jangan mengarang objek, teks, atau kejadian yang tidak tampak di frame.\n"
        f"Daftar rentang scene:\n{scene_lines}{hint_note}{asr_note}\n\n"
        "Kembalikan HANYA JSON valid dengan format:\n"
        '{"scenes": [{"index": 0, "start_time": 0.0, "end_time": 5.0, '
        '"scene_description": "...", "main_activity": "...", '
        '"key_objects": ["..."], "important_event": "...", '
        '"confidence_score": 0.9, "recommended_narration": "..."}]}'
    )

    try:
        raw_reply = ""
        if provider_id == "gemini":
            parts: list[dict[str, Any]] = [{"text": prompt}]
            for f in valid_frames:
                parts.append({"text": f"Scene {f['index'] + 1} ({f['start_time']:.2f}s-{f['end_time']:.2f}s):"})
                parts.append({"inline_data": {"mime_type": "image/jpeg", "data": f["frame_b64"]}})
            clean_model = model.removeprefix("models/")
            url = f"https://generativelanguage.googleapis.com/v1beta/models/{clean_model}:generateContent"
            with httpx.Client(timeout=90) as client:
                r = client.post(
                    url,
                    params={"key": key},
                    json={"contents": [{"parts": parts}], "generationConfig": {"temperature": 0.2}},
                )
            if r.status_code == 200:
                cands = (r.json() or {}).get("candidates") or []
                if cands:
                    raw_reply = "".join(p.get("text", "") for p in ((cands[0].get("content") or {}).get("parts") or []))
            else:
                return None, False, f"Gemini Vision HTTP {r.status_code}"
        else:
            content: list[dict[str, Any]] = [{"type": "text", "text": prompt}]
            for f in valid_frames:
                content.append({"type": "text", "text": f"Scene {f['index'] + 1} ({f['start_time']:.2f}s-{f['end_time']:.2f}s):"})
                content.append({"type": "image_url", "image_url": {"url": f"data:image/jpeg;base64,{f['frame_b64']}"}})
            with httpx.Client(timeout=90) as client:
                r = client.post(
                    f"{prov.base_url()}/chat/completions",
                    headers=prov.build_headers(key),
                    json={
                        "model": model,
                        "messages": [{"role": "user", "content": content}],
                        "temperature": 0.2,
                    },
                )
            if r.status_code == 200:
                raw_reply = (r.json()["choices"][0]["message"].get("content") or "").strip()
            else:
                return None, False, f"Model {model} ({provider_id}) belum mendukung input gambar (HTTP {r.status_code})."

        parsed = _parse_json_payload(raw_reply)
        if parsed and isinstance(parsed.get("scenes"), list) and parsed["scenes"]:
            return parsed["scenes"], True, f"Analisis Vision AI berhasil ({len(valid_frames)} scene via {provider_id})."
        return None, False, "Respon Vision AI tidak berbentuk JSON scene yang valid."
    except Exception as exc:  # noqa: BLE001
        return None, False, f"Vision AI gagal dihubungi ({exc.__class__.__name__})."


def analyze_video(
    video_path: Path,
    language: str = "id",
    topic_hint: str = "",
    on_progress: Any = None,
) -> dict[str, Any]:
    """Jalankan pipeline analisis video lengkap (metadata -> scene detection -> frame sampling -> ASR -> Vision AI)."""
    if on_progress:
        on_progress(10, "Membaca metadata video…")
    meta = probe_video_metadata(video_path)

    if on_progress:
        on_progress(25, "Mendeteksi perubahan scene…")
    scenes = detect_scenes(video_path, meta["duration_s"])

    if on_progress:
        on_progress(45, f"Mengambil {len(scenes)} frame representatif…")
    frames = extract_scene_frames(video_path, scenes)

    existing_asr = ""
    if meta["has_audio"]:
        if on_progress:
            on_progress(60, "Memeriksa audio & transkrip existing…")
        existing_asr = inspect_existing_audio(video_path, meta["duration_s"], language=language)

    if on_progress:
        on_progress(75, "Menganalisis isi scene dengan Vision AI…")
    ai_scenes, vision_used, note = _call_vision_scenes(frames, language, topic_hint, existing_asr)

    final_scenes: list[dict[str, Any]] = []
    for idx, sc in enumerate(frames):
        ai_item = (ai_scenes[idx] if ai_scenes and idx < len(ai_scenes) else {}) or {}
        desc = str(ai_item.get("scene_description") or "").strip()
        if not desc:
            desc = (
                f"Segmen visual {sc['start_time']:.1f}s – {sc['end_time']:.1f}s"
                + (f" ({topic_hint.strip()})" if topic_hint.strip() else "")
            )
        final_scenes.append({
            "index": idx,
            "start_time": sc["start_time"],
            "end_time": sc["end_time"],
            "scene_description": desc,
            "main_activity": str(ai_item.get("main_activity") or ("Aktivitas pada layar" if language == "id" else "On-screen activity")),
            "key_objects": ai_item.get("key_objects") if isinstance(ai_item.get("key_objects"), list) else [],
            "important_event": str(ai_item.get("important_event") or desc),
            "confidence_score": float(ai_item.get("confidence_score") or (0.85 if vision_used else 0.4)),
            "recommended_narration": str(ai_item.get("recommended_narration") or desc),
        })

    if on_progress:
        on_progress(100, "Analisis video selesai.")

    return {
        "metadata": meta,
        "scenes": final_scenes,
        "existing_asr": existing_asr,
        "vision_used": vision_used,
        "note": note,
    }
