"""Auto-Narasi Video Hening untuk AryoClip:
1. Ekstrak keyframe video hening dengan FFmpeg
2. Buat naskah narasi lewat AI Vision / LLM
3. Sintesis suara TTS (edge-tts / OpenAI TTS / Windows SpeechSynthesizer fallback)
4. Sinkronkan subtitle ASS/SRT dan gabungkan menjadi MP4 siap tayang.
"""
from __future__ import annotations

import base64
import json
import os
import subprocess
import tempfile
from pathlib import Path

import httpx

import ai_providers
import captions
import keys
from config import FFMPEG, FFPROBE, FONTS


def probe_duration(video_path: Path) -> float:
    cmd = [
        str(FFPROBE),
        "-v", "error",
        "-show_entries", "format=duration",
        "-of", "default=noprint_wrappers=1:nokey=1",
        str(video_path),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=20)
    try:
        return max(1.0, float((proc.stdout or "").strip()))
    except ValueError:
        return 10.0


def extract_keyframes(video_path: Path, count: int = 6) -> list[tuple[float, str]]:
    """Ambil maksimal `count` frame JPEG (timestamp_s, base64) merata sepanjang video."""
    if not video_path.is_file():
        raise FileNotFoundError(f"Video tidak ditemukan: {video_path}")
    dur = probe_duration(video_path)
    n = max(1, min(8, int(count)))
    frames: list[tuple[float, str]] = []
    with tempfile.TemporaryDirectory(prefix="aryoclip-kf-") as td:
        for i in range(n):
            ts = max(0.1, (dur * (i + 0.5)) / n)
            jpg = Path(td) / f"kf_{i}.jpg"
            cmd = [
                str(FFMPEG), "-y",
                "-ss", f"{ts:.3f}",
                "-i", str(video_path),
                "-vf", "scale=960:-2",
                "-frames:v", "1", "-q:v", "3",
                str(jpg),
            ]
            subprocess.run(cmd, capture_output=True, timeout=20)
            if jpg.is_file():
                frames.append((round(ts, 1), base64.b64encode(jpg.read_bytes()).decode("ascii")))
    return frames


def generate_narration_script(
    frames: list[tuple[float, str]] | list[str],
    topic: str,
    language: str,
    duration_s: float,
    provider_id: str,
    model: str,
) -> tuple[str, bool, str]:
    """Bangun naskah narasi akurat dari isi frame video; kembalikan (script, vision_used, note)."""
    target_words = max(14, min(160, round(duration_s * 2.2)))
    lang_name = "Bahasa Indonesia" if language == "id" else "English"
    topic_hint = topic.strip()
    sys_prompt = (
        f"Kamu adalah penulis naskah voiceover yang sangat teliti. Tulis naskah narasi dalam {lang_name} "
        f"sekitar {target_words} kata untuk video berdurasi {duration_s:.0f} detik. "
        "Baca teks, tombol, menu, atau aktivitas yang BENAR-BENAR terlihat pada gambar-gambar frame video secara berurutan. "
        "Jangan mengarang fitur atau adegan yang tidak ada di gambar. "
        "Langsung tulis teks narasi yang siap dibacakan tanpa heading, bullet, atau timestamp."
    )
    user_intro = (
        f"Konteks tambahan dari pengguna: {topic_hint}."
        if topic_hint
        else "Jelaskan apa yang terlihat di layar secara berurutan dari awal hingga akhir video."
    )

    norm_frames: list[tuple[float, str]] = [
        (f if isinstance(f, tuple) else (0.0, f)) for f in (frames or [])
    ]

    key = keys.get(provider_id)
    vision_note = ""
    try:
        prov = ai_providers.get_provider(provider_id)
        if not key and not prov.spec.key_optional:
            return (
                _fallback_script(topic_hint, language),
                False,
                f"API key {prov.spec.label} belum diisi — memakai naskah template.",
            )

        if norm_frames:
            if provider_id == "gemini":
                parts: list[dict] = [{"text": f"{sys_prompt}\n\n{user_intro}"}]
                for idx, (ts, b64) in enumerate(norm_frames[:8], 1):
                    parts.append({"text": f"Frame {idx} (detik {ts:.1f}s):"})
                    parts.append({"inline_data": {"mime_type": "image/jpeg", "data": b64}})
                clean_model = model.removeprefix("models/")
                url = f"https://generativelanguage.googleapis.com/v1beta/models/{clean_model}:generateContent"
                with httpx.Client(timeout=60) as client:
                    r = client.post(
                        url,
                        params={"key": key},
                        json={
                            "contents": [{"parts": parts}],
                            "generationConfig": {"temperature": 0.2},
                        },
                    )
                    if r.status_code == 404:
                        # Model mungkin sudah pensiun untuk user baru: cari model generateContent aktif dari API key ini
                        rm = client.get(
                            "https://generativelanguage.googleapis.com/v1beta/models",
                            params={"key": key},
                        )
                        if rm.status_code == 200:
                            cands_m = [
                                m.get("name", "").removeprefix("models/")
                                for m in (rm.json() or {}).get("models") or []
                                if "generateContent" in (m.get("supportedGenerationMethods") or [])
                                and "gemini" in (m.get("name") or "").lower()
                                and "embedding" not in (m.get("name") or "").lower()
                            ]
                            cands_m.sort(key=lambda n: (0 if "flash" in n else 1, n), reverse=False)
                            # Prioritaskan versi terbaru (mis. 3.x / 2.5-pro) dan coba semua sampai ada yang aktif (bukan 404)
                            cands_m.sort(key=lambda n: (0 if "flash" in n else 1, [-int(x) for x in __import__("re").findall(r"\d+", n)]))
                            for alt in cands_m:
                                if alt == clean_model:
                                    continue
                                r = client.post(
                                    f"https://generativelanguage.googleapis.com/v1beta/models/{alt}:generateContent",
                                    params={"key": key},
                                    json={
                                        "contents": [{"parts": parts}],
                                        "generationConfig": {"temperature": 0.2},
                                    },
                                )
                                if r.status_code == 200:
                                    break
                if r.status_code == 200:
                    cands = (r.json() or {}).get("candidates") or []
                    txt = "".join(
                        p.get("text", "")
                        for p in ((cands[0].get("content") or {}).get("parts") or [])
                    ).strip() if cands else ""
                    if txt:
                        return txt, True, f"Dibuat dengan Gemini Vision ({len(norm_frames[:8])} frame)"
                vision_note = f"Gemini Vision HTTP {r.status_code}: {r.text[:140]}"
            else:
                content: list[dict] = [{"type": "text", "text": user_intro}]
                for idx, (ts, b64) in enumerate(norm_frames[:8], 1):
                    content.append({"type": "text", "text": f"Frame {idx} (detik {ts:.1f}s):"})
                    content.append({"type": "image_url", "image_url": {"url": f"data:image/jpeg;base64,{b64}"}})
                with httpx.Client(timeout=60) as client:
                    r = client.post(
                        f"{prov.base_url()}/chat/completions",
                        headers=prov.build_headers(key),
                        json={
                            "model": model,
                            "messages": [
                                {"role": "system", "content": sys_prompt},
                                {"role": "user", "content": content},
                            ],
                            "temperature": 0.2,
                        },
                    )
                if r.status_code == 200:
                    txt = (r.json()["choices"][0]["message"].get("content") or "").strip()
                    if txt:
                        return txt, True, f"Dibuat dengan AI Vision ({len(norm_frames[:8])} frame)"
                vision_note = f"Model {model} ({provider_id}) belum mendukung input gambar (HTTP {r.status_code})."

        if topic_hint:
            from proc import Job  # noqa: PLC0415
            txt = prov.chat(model, key, sys_prompt, user_intro, Job(), json_mode=False)
            if txt:
                return txt.strip(), False, vision_note or "Dibuat dari topik teks (tanpa AI Vision)."
    except Exception as exc:  # noqa: BLE001
        vision_note = f"AI Vision gagal dihubungi ({exc.__class__.__name__})."

    return _fallback_script(topic_hint, language), False, vision_note or "Memakai naskah template."


def _fallback_script(topic_hint: str, language: str) -> str:
    ctx = topic_hint or ("rekaman layar desktop ini" if language == "id" else "this screen recording")
    if language == "id":
        return (
            f"Berikut adalah tampilan {ctx}. "
            "Perhatikan alur utama yang ditampilkan di layar agar lebih mudah dipahami dan langsung dipraktikkan."
        )
    return (
        f"Here is a walkthrough of {ctx}. "
        "Follow the key steps shown on screen so you can apply this workflow right away."
    )


def list_tts_voices() -> list[dict[str, str]]:
    """Daftar suara TTS yang tersedia (edge-tts neural jika ada + Windows SAPI lokal)."""
    voices: list[dict[str, str]] = []
    try:
        import edge_tts  # type: ignore  # noqa: F401, PLC0415

        voices.extend([
            {"id": "id-ID-ArdiNeural", "label": "Ardi — Pria Indonesia (Neural)", "language": "id", "engine": "edge-tts"},
            {"id": "id-ID-GadisNeural", "label": "Gadis — Wanita Indonesia (Neural)", "language": "id", "engine": "edge-tts"},
            {"id": "en-US-GuyNeural", "label": "Guy — Male English (Neural)", "language": "en", "engine": "edge-tts"},
            {"id": "en-US-JennyNeural", "label": "Jenny — Female English (Neural)", "language": "en", "engine": "edge-tts"},
        ])
    except Exception:  # noqa: BLE001
        pass

    if os.name == "nt":
        ps_list = (
            "Add-Type -AssemblyName System.Speech; "
            "$sp = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
            "$sp.GetInstalledVoices() | Where-Object { $_.Enabled } | ForEach-Object { "
            "$i = $_.VoiceInfo; \"$($i.Name)|$($i.Culture.Name)|$($i.Gender)\" }; "
            "$sp.Dispose();"
        )
        try:
            proc = subprocess.run(
                ["powershell", "-NoProfile", "-Command", ps_list],
                capture_output=True, text=True, timeout=15,
            )
            if proc.returncode == 0:
                for line in (proc.stdout or "").splitlines():
                    parts = [p.strip() for p in line.split("|")]
                    if len(parts) >= 2 and parts[0]:
                        lang = "id" if parts[1].lower().startswith("id") else "en"
                        voices.append({
                            "id": f"sapi:{parts[0]}",
                            "label": f"{parts[0]} ({parts[1]} · Offline)",
                            "language": lang,
                            "engine": "sapi",
                        })
        except Exception:  # noqa: BLE001
            pass

    if not voices:
        voices.append({"id": "default", "label": "Suara Sistem Default", "language": "id", "engine": "sapi"})
    return voices


def _synth_windows_sapi(text: str, out_wav: Path, voice_name: str | None = None) -> bool:
    if os.name != "nt":
        return False
    ps_script = (
        "Add-Type -AssemblyName System.Speech; "
        "$sp = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        "if ($env:ARYO_TTS_VOICE) { try { $sp.SelectVoice($env:ARYO_TTS_VOICE) } catch {} }; "
        "$sp.SetOutputToWaveFile($env:ARYO_TTS_OUT); "
        "$sp.Speak($env:ARYO_TTS_TEXT); "
        "$sp.Dispose();"
    )
    env = {
        **os.environ,
        "ARYO_TTS_OUT": str(out_wav),
        "ARYO_TTS_TEXT": text,
        "ARYO_TTS_VOICE": (voice_name or "").strip(),
    }
    proc = subprocess.run(
        ["powershell", "-NoProfile", "-Command", ps_script],
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    return proc.returncode == 0 and out_wav.is_file() and out_wav.stat().st_size > 100


def synthesize_tts(text: str, out_dir: Path, language: str = "id", voice: str | None = None) -> Path:
    """Sintesis suara narasi ke file audio (edge-tts -> Windows SAPI fallback)."""
    clean = " ".join((text or "").split())
    if not clean:
        raise ValueError("Naskah narasi tidak boleh kosong")
    out_dir.mkdir(parents=True, exist_ok=True)
    v = (voice or "").strip()

    # 1. Coba edge-tts jika tidak dipaksa sapi:
    if not v.startswith("sapi:"):
        try:
            import asyncio
            import edge_tts  # type: ignore  # noqa: PLC0415

            chosen_voice = v if (v and "Neural" in v) else ("id-ID-ArdiNeural" if language == "id" else "en-US-GuyNeural")
            out_mp3 = out_dir / "narration.mp3"

            async def _run():
                comm = edge_tts.Communicate(clean, chosen_voice)
                await comm.save(str(out_mp3))

            asyncio.run(_run())
            if out_mp3.is_file() and out_mp3.stat().st_size > 100:
                return out_mp3
        except Exception:  # noqa: BLE001
            pass

    # 2. Fallback offline bawaan Windows (System.Speech)
    sapi_name = v[5:] if v.startswith("sapi:") else None
    out_wav = out_dir / "narration.wav"
    if _synth_windows_sapi(clean, out_wav, voice_name=sapi_name):
        return out_wav

    raise RuntimeError("Tidak ada engine TTS yang tersedia di sistem ini")


def build_timed_words(script: str, audio_dur_s: float) -> list[dict]:
    """Bagi naskah menjadi daftar kata [{t, s, e}] proporsional terhadap durasi audio."""
    tokens = [w for w in (script or "").split() if w.strip()]
    if not tokens:
        return []
    dur = max(1.0, float(audio_dur_s))
    weights = [max(2, len(t)) for t in tokens]
    total_w = sum(weights)
    cur = 0.05
    usable = max(0.5, dur - 0.1)
    words: list[dict] = []
    for tok, w in zip(tokens, weights):
        span = usable * (w / total_w)
        words.append({"t": tok, "s": round(cur, 3), "e": round(cur + span, 3)})
        cur += span
    return words


def render_narrated_video(
    video_path: Path,
    audio_path: Path,
    words: list[dict],
    out_mp4: Path,
    work_dir: Path,
    style: dict | None = None,
    aspect: str = "9:16",
) -> tuple[Path, str]:
    """Gabungkan video hening + audio voiceover + subtitle ASS menjadi MP4."""
    work_dir.mkdir(parents=True, exist_ok=True)
    out_mp4.parent.mkdir(parents=True, exist_ok=True)

    audio_dur = probe_duration(audio_path)
    video_dur = probe_duration(video_path)
    total_dur = max(video_dur, audio_dur) if video_dur >= audio_dur else audio_dur

    W, H = (1080, 1920) if aspect == "9:16" else (1280, 720)
    ass_path = work_dir / "narration.ass"
    ass_text = captions.build_ass(
        words, 0.0, total_dur, W, H, style=style, subtitles=bool(words)
    )
    ass_path.write_text(ass_text, encoding="utf-8")
    srt_text = captions.build_srt(words, 0.0, total_dur, style=style)

    from render import rel_filter_path  # noqa: PLC0415

    fonts_arg = f":fontsdir={rel_filter_path(FONTS, work_dir)}" if FONTS.exists() else ""

    if aspect == "9:16":
        bg = f"[0:v]scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},boxblur=20:2[bg]"
        fg = f"[0:v]scale={W}:-2:force_original_aspect_ratio=decrease[fg]"
        v_chain = f"{bg};{fg};[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1,ass={ass_path.name}{fonts_arg}[v]"
    else:
        v_chain = f"[0:v]scale={W}:{H}:force_original_aspect_ratio=decrease,pad={W}:{H}:(ow-iw)/2:(oh-ih)/2,setsar=1,ass={ass_path.name}{fonts_arg}[v]"

    cmd = [
        str(FFMPEG), "-y",
        "-stream_loop", "-1", "-i", str(video_path),
        "-i", str(audio_path),
        "-filter_complex", v_chain,
        "-map", "[v]",
        "-map", "1:a:0",
        "-t", f"{total_dur:.3f}",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
        "-movflags", "+faststart",
        str(out_mp4),
    ]
    proc = subprocess.run(cmd, cwd=str(work_dir), capture_output=True, text=True, timeout=180)
    if proc.returncode != 0 or not out_mp4.is_file():
        raise RuntimeError(f"FFmpeg gagal merender video narasi: {proc.stderr[-400:]}")
    return out_mp4, srt_text
