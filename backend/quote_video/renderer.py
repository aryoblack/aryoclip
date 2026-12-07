"""FFmpeg Render Engine & Persistent SQLite Background Queue untuk AI Quote Video."""
from __future__ import annotations

import json
import os
import queue
import subprocess
import tempfile
import textwrap
import threading
from pathlib import Path
from typing import Any

import captions
import config
import db
import narrator
import styles
from logging_util import get_logger, redact_secrets
from quote_video import voice_clone
from quote_video.generator import AryoQuoteTTSProvider
from quote_video.providers import RenderProvider
from quote_video.templates import get_template

log = get_logger("aryoclip.quote_video.renderer")

RES_MAP: dict[str, tuple[int, int]] = {
    "1080x1920": (1080, 1920),
    "720x1280": (720, 1280),
    "1080x1080": (1080, 1080),
    "1920x1080": (1920, 1080),
}

_job_queue: queue.Queue[str] = queue.Queue()
_cancel_flags: dict[str, threading.Event] = {}
_worker_started = False
_worker_lock = threading.Lock()


def outputs_root() -> Path:
    d = config.DATA / "quote_outputs"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _set_job(job_id: str, **fields: Any) -> None:
    if not fields:
        return
    cols = ", ".join(f"{k}=?" for k in fields)
    vals = [*fields.values(), job_id]
    db.exec_(f"UPDATE render_jobs SET {cols} WHERE id=?", vals)


def _build_quote_ass(
    project: dict[str, Any],
    scenes: list[dict[str, Any]],
    words: list[dict[str, Any]],
    W: int,
    H: int,
    tpl_cfg: dict[str, Any],
) -> str:
    sub_cfg = json.loads(project.get("subtitle_config") or "{}")
    style_id = sub_cfg.get("style_id") or tpl_cfg.get("subtitle_style") or styles.DEFAULT_ID
    base_st = dict(styles.get(style_id) or styles.get(styles.DEFAULT_ID) or captions.DEFAULT_STYLE)

    if sub_cfg.get("font_family") in styles.FONT_FILES:
        base_st["font_family"] = sub_cfg["font_family"]
    elif tpl_cfg.get("font_family") in styles.FONT_FILES:
        base_st["font_family"] = tpl_cfg["font_family"]
    if sub_cfg.get("font_size"):
        base_st["font_size"] = max(24, min(160, int(sub_cfg["font_size"])))
    if sub_cfg.get("color"):
        base_st["color"] = sub_cfg["color"]
    if sub_cfg.get("highlight_color"):
        base_st["highlight_color"] = sub_cfg["highlight_color"]
    if sub_cfg.get("position_y") is not None:
        base_st["position_y"] = max(0.15, min(0.84, float(sub_cfg["position_y"])))
    else:
        # Zona aman platform sosial (hindari tertutup UI bawah Shorts/Reels/TikTok)
        base_st["position_y"] = 0.66 if H > W else 0.78
    if sub_cfg.get("animation") in ("none", "pop", "bounce", "karaoke"):
        base_st["animation"] = sub_cfg["animation"]
    if "box" in sub_cfg:
        base_st["box"] = 1 if sub_cfg["box"] else 0

    dur = float(project.get("duration_s") or 30)
    kw = [k.strip() for k in str(sub_cfg.get("keywords") or "").split(",") if k.strip()] or None

    # Bangun kata sinkron dari scenes jika tidak ada words audio
    if not words and scenes:
        cur = 0.2
        words = []
        for sc in scenes:
            sd = max(1.0, float(sc.get("duration_s") or 5.0))
            txt = (sc.get("subtitle") or sc.get("narration") or sc.get("quote_text") or "").strip()
            toks = [w for w in txt.split() if w]
            if toks:
                step = max(0.12, (sd - 0.3) / len(toks))
                t = cur
                for tok in toks:
                    words.append({"t": tok, "s": round(t, 3), "e": round(t + step, 3)})
                    t += step
            cur += sd

    quote_banner = (project.get("selected_quote") or "").strip()
    if quote_banner:
        quote_banner = "\n".join(textwrap.wrap(quote_banner, width=28 if H >= W else 44)[:4])

    return captions.build_ass(
        words,
        0.0,
        dur,
        W,
        H,
        style=base_st,
        subtitles=bool(words),
        title=quote_banner or None,
        title_y=0.22 if H > W else 0.14,
        highlight_keywords=kw,
    )


def render_quote_project(project_id: str, job_id: str, cancel_ev: threading.Event) -> dict[str, Any]:
    proj = db.one("SELECT * FROM quote_projects WHERE id=?", (project_id,))
    if not proj:
        raise RuntimeError("Project tidak ditemukan")

    res_str = proj.get("resolution") or "1080x1920"
    W, H = RES_MAP.get(res_str, (1080, 1920))
    dur = float(proj.get("duration_s") or 30)

    tpl = get_template(proj.get("template_id")) or get_template("tpl-dark-aesthetic")
    tpl_cfg = (tpl or {}).get("config") or {}
    vis_cfg = json.loads(proj.get("visual_config") or "{}")
    voice_cfg = json.loads(proj.get("voice_config") or "{}")

    scenes = db.all_("SELECT * FROM quote_scenes WHERE project_id=? ORDER BY scene_number ASC", (project_id,))
    proj_assets = db.all_(
        """SELECT pa.role, pa.crop_json, ma.media_type, ma.file_path
           FROM project_assets pa JOIN media_assets ma ON ma.id = pa.asset_id
           WHERE pa.project_id=?""",
        (project_id,),
    )
    bg_asset = next((a for a in proj_assets if a["role"] == "background" and Path(a["file_path"]).is_file()), None)
    music_asset = next((a for a in proj_assets if a["role"] == "music" and Path(a["file_path"]).is_file()), None)

    out_dir = outputs_root()
    out_file = out_dir / f"quote_{project_id[:8]}_{job_id[:6]}.mp4"

    with tempfile.TemporaryDirectory(prefix="aryoclip-qv-") as td:
        work = Path(td)
        if cancel_ev.is_set():
            raise InterruptedError("Dibatalkan")

        # 1. Audio voice-over
        _set_job(job_id, progress=20.0, current_step="Menyiapkan voice-over")
        voice_path: Path | None = None
        words: list[dict[str, Any]] = []
        use_voice = voice_cfg.get("enabled", True)
        script_text = (proj.get("script_text") or proj.get("selected_quote") or "").strip()

        if use_voice and (script_text or str(voice_cfg.get("voice") or "").startswith("custom:")):
            existing_audio = Path(proj.get("audio_path") or "")
            selected_voice = str(voice_cfg.get("voice") or "").strip()
            spd = float(voice_cfg.get("speed") or 1.0)
            tts = AryoQuoteTTSProvider()

            if selected_voice.startswith(("clone:", "rvc:")):
                aid = "local" if selected_voice.startswith("rvc:") else selected_voice.split(":", 1)[1].strip()
                txt_to_read = script_text or (proj.get("selected_quote") or "").strip()
                raw_cloned = voice_clone.synthesize_cloned_tts(
                    txt_to_read,
                    aid,
                    work / "tts",
                    language=proj.get("language") or "id",
                )
                voice_path = tts._apply_speed(raw_cloned, spd)
            elif selected_voice.startswith("custom:"):
                aid = selected_voice.split(":", 1)[1].strip()
                v_asset = db.one("SELECT * FROM media_assets WHERE id=? AND media_type='audio'", (aid,))
                if v_asset and Path(v_asset["file_path"]).is_file():
                    tts_dir = work / "tts"
                    tts_dir.mkdir(parents=True, exist_ok=True)
                    src_v = Path(v_asset["file_path"])
                    copied = tts_dir / f"custom_voice{src_v.suffix.lower()}"
                    copied.write_bytes(src_v.read_bytes())
                    voice_path = tts._apply_speed(copied, spd)
            if voice_path is None and existing_audio.is_file():
                voice_path = existing_audio
            if voice_path is None and script_text:
                voice_path = tts.generate_audio(
                    script_text,
                    work / "tts",
                    language=proj.get("language") or "id",
                    voice=selected_voice or None,
                    speed=spd,
                )
            if voice_path is not None and voice_path.is_file():
                audio_dur = narrator.probe_duration(voice_path)
                if script_text:
                    words = narrator.build_timed_words(script_text, min(dur, audio_dur))

        if cancel_ev.is_set():
            raise InterruptedError("Dibatalkan")

        # 2. Subtitle ASS
        _set_job(job_id, progress=40.0, current_step="Menyusun subtitle & tipografi")
        ass_path = work / "quote.ass"
        ass_text = _build_quote_ass(proj, scenes, words, W, H, tpl_cfg)
        ass_path.write_text(ass_text, encoding="utf-8")

        # 3. Bangun filtergraph FFmpeg aman (tanpa shell=True)
        _set_job(job_id, progress=55.0, current_step="Merender video FFmpeg")
        inputs: list[str] = []
        if bg_asset and bg_asset["media_type"] == "video":
            inputs.extend(["-stream_loop", "-1", "-i", bg_asset["file_path"]])
            v_chain = f"[0:v]scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},setsar=1"
        elif bg_asset and bg_asset["media_type"] == "image":
            inputs.extend(["-loop", "1", "-framerate", "24", "-i", bg_asset["file_path"]])
            # Ken Burns zoom halus pada gambar statis (di-render di resolusi setengah lalu upscale cepat)
            zw, zh = max(360, W // 2), max(640, H // 2)
            v_chain = (
                f"[0:v]scale={int(zw*1.12)}:{int(zh*1.12)}:force_original_aspect_ratio=increase,"
                f"crop={int(zw*1.12)}:{int(zh*1.12)},"
                f"zoompan=z='min(zoom+0.0006,1.10)':d={int(dur*24)}:x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s={zw}x{zh}:fps=24,"
                f"scale={W}:{H}:flags=bilinear,setsar=1"
            )
        else:
            bg_hex = str(vis_cfg.get("bg_color") or tpl_cfg.get("bg_color") or "#0A1214").lstrip("#")
            acc_hex = str(tpl_cfg.get("bg_accent") or "#115E59").lstrip("#")
            inputs.extend(["-f", "lavfi", "-i", f"color=c=0x{bg_hex}:s={W}x{H}:r=30:d={dur:.2f}"])
            v_chain = f"[0:v]drawbox=x=0:y=0:w={W}:h={int(H*0.38)}:color=0x{acc_hex}@0.30:t=fill"

        blur_val = int(vis_cfg.get("blur", tpl_cfg.get("blur", 0)) or 0)
        if blur_val > 0 and bg_asset:
            v_chain += f",boxblur={min(25, blur_val)}:1"

        ov_op = float(vis_cfg.get("overlay_opacity", tpl_cfg.get("overlay_opacity", 0.45)))
        ov_op = max(0.0, min(0.85, ov_op))
        if ov_op > 0:
            v_chain += f",drawbox=x=0:y=0:w=iw:h=ih:color=black@{ov_op:.2f}:t=fill"

        from render import rel_filter_path  # noqa: PLC0415
        fonts_arg = f":fontsdir={rel_filter_path(config.FONTS, work)}" if config.FONTS.exists() else ""
        v_chain += f",ass={ass_path.name}{fonts_arg}[vout]"

        filter_parts = [v_chain]
        next_idx = 1
        audio_map = None

        voice_vol = max(0.1, min(2.0, float(voice_cfg.get("volume", tpl_cfg.get("voice_volume", 1.0)))))
        music_vol = max(0.02, min(0.8, float(voice_cfg.get("music_volume", tpl_cfg.get("music_volume", 0.16)))))

        if voice_path and music_asset:
            v_idx = next_idx
            m_idx = next_idx + 1
            inputs.extend(["-i", str(voice_path), "-stream_loop", "-1", "-i", music_asset["file_path"]])
            filter_parts.append(
                f"[{v_idx}:a]volume={voice_vol:.2f},aresample=48000,asplit=2[va][vsc];"
                f"[{m_idx}:a]volume={music_vol:.2f},aresample=48000[ma];"
                f"[ma][vsc]sidechaincompress=threshold=0.04:ratio=6:attack=25:release=250[mduck];"
                f"[va][mduck]amix=inputs=2:duration=first:normalize=0,loudnorm=I=-14:TP=-1.5:LRA=11[aout]"
            )
            audio_map = "[aout]"
        elif voice_path:
            v_idx = next_idx
            inputs.extend(["-i", str(voice_path)])
            filter_parts.append(f"[{v_idx}:a]volume={voice_vol:.2f},aresample=48000,loudnorm=I=-14:TP=-1.5:LRA=11[aout]")
            audio_map = "[aout]"
        elif music_asset:
            m_idx = next_idx
            inputs.extend(["-stream_loop", "-1", "-i", music_asset["file_path"]])
            filter_parts.append(f"[{m_idx}:a]volume={music_vol:.2f},aresample=48000[aout]")
            audio_map = "[aout]"
        else:
            inputs.extend(["-f", "lavfi", "-i", f"anullsrc=r=48000:cl=stereo:d={dur:.2f}"])
            audio_map = f"{next_idx}:a"

        cmd = [
            str(config.FFMPEG), "-y",
            *inputs,
            "-filter_complex", ";".join(filter_parts),
            "-map", "[vout]",
            "-map", audio_map,
            "-t", f"{dur:.3f}",
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
            "-movflags", "+faststart",
            str(out_file),
        ]

        ff_log = work / "ffmpeg.log"
        with ff_log.open("w", encoding="utf-8", errors="ignore") as lf:
            proc = subprocess.Popen(cmd, cwd=str(work), stdout=subprocess.DEVNULL, stderr=lf)
            while proc.poll() is None:
                if cancel_ev.is_set():
                    proc.terminate()
                    raise InterruptedError("Dibatalkan")
                cancel_ev.wait(0.25)
        if proc.returncode != 0 or not out_file.is_file():
            stderr_txt = ff_log.read_text(encoding="utf-8", errors="ignore") if ff_log.is_file() else ""
            raise RuntimeError(f"FFmpeg gagal: {stderr_txt[-350:]}")

    size_b = out_file.stat().st_size
    oid = db.new_id()
    db.exec_(
        """INSERT INTO render_outputs (id, project_id, job_id, file_path, resolution, duration_s, size_bytes, created_at)
           VALUES (?,?,?,?,?,?,?,?)""",
        (oid, project_id, job_id, str(out_file), res_str, dur, size_b, db.now()),
    )
    return {"output_id": oid, "file_path": str(out_file), "size_bytes": size_b, "duration_s": dur}


def _worker_loop() -> None:
    while True:
        job_id = _job_queue.get()
        ev = _cancel_flags.setdefault(job_id, threading.Event())
        job = db.one("SELECT * FROM render_jobs WHERE id=?", (job_id,))
        if not job or job["status"] == "cancelled" or ev.is_set():
            _job_queue.task_done()
            continue

        pid = job["project_id"]
        _set_job(job_id, status="processing", progress=5.0, current_step="Memulai render", started_at=db.now(), error=None)
        db.update("quote_projects", pid, {"status": "rendering"})
        try:
            render_quote_project(pid, job_id, ev)
            _set_job(job_id, status="completed", progress=100.0, current_step="Selesai", completed_at=db.now())
            db.update("quote_projects", pid, {"status": "completed"})
        except InterruptedError:
            _set_job(job_id, status="cancelled", current_step="Dibatalkan", completed_at=db.now())
            db.update("quote_projects", pid, {"status": "ready"})
        except Exception as exc:  # noqa: BLE001
            err = redact_secrets(str(exc))
            log.error("Quote render failed (%s): %s", job_id, err)
            _set_job(job_id, status="failed", current_step="Gagal", error=err, completed_at=db.now())
            db.update("quote_projects", pid, {"status": "failed"})
        finally:
            _cancel_flags.pop(job_id, None)
            _job_queue.task_done()


def start_worker() -> None:
    global _worker_started
    with _worker_lock:
        if not _worker_started:
            threading.Thread(target=_worker_loop, name="aryoclip-quote-worker", daemon=True).start()
            _worker_started = True


class SQLiteQuoteRenderProvider(RenderProvider):
    def create_render_job(self, project_id: str) -> dict[str, Any]:
        start_worker()
        jid = db.new_id()
        now = db.now()
        db.exec_(
            """INSERT INTO render_jobs (id, project_id, status, progress, current_step, created_at)
               VALUES (?,?,'pending',0,'Menunggu antrian',?)""",
            (jid, project_id, now),
        )
        _cancel_flags[jid] = threading.Event()
        _job_queue.put(jid)
        return self.get_job_status(jid) or {}

    def get_job_status(self, job_id: str) -> dict[str, Any] | None:
        return db.one("SELECT * FROM render_jobs WHERE id=?", (job_id,))

    def cancel_render_job(self, job_id: str) -> dict[str, Any]:
        ev = _cancel_flags.get(job_id)
        if ev:
            ev.set()
        _set_job(job_id, status="cancelled", current_step="Dibatalkan", completed_at=db.now())
        return self.get_job_status(job_id) or {}

    def retry_render_job(self, job_id: str) -> dict[str, Any]:
        old = self.get_job_status(job_id)
        if not old:
            raise KeyError("Render job tidak ditemukan")
        return self.create_render_job(old["project_id"])
