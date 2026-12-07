"""Antrian kerja + pipeline fetch -> transcribe -> detect -> render.

Satu worker thread: satu pekerjaan jalan pada satu waktu supaya laptop tetap ringan.
Progres dikirim sebagai event (dibaca UI lewat SSE).
"""
import json
import queue
import shutil
import threading
import time
import traceback
from datetime import datetime
from pathlib import Path

import db
import keys
from config import COOKIES_FILE, DATA, DEFAULT_OUTPUT
from detect import detect
from fetch import download, safe_name
from logging_util import redact_secrets
from proc import Cancelled, Job, probe
from render import clip_segments, render_clip
import styles
from tracking import analyze
from transcribe import transcribe_online

_q: "queue.Queue[tuple]" = queue.Queue()
_jobs: dict[str, Job] = {}
_events: dict[str, list] = {}
_event_seq: dict[str, int] = {}
_cond = threading.Condition()
_jobs_lock = threading.Lock()


# ---------- event ----------

def emit(session_id, kind, **data):
    with _cond:
        lst = _events.setdefault(session_id, [])
        seq = _event_seq.get(session_id, 0)
        _event_seq[session_id] = seq + 1
        lst.append({"seq": seq, "kind": kind, "ts": time.time(), **data})
        if len(lst) > 2000:
            del lst[:500]
        _cond.notify_all()


_last_prog = {}


def progress(session_id, stage, pct, detail=None, force=False):
    """Kirim progres maksimal 4x per detik per sesi (kecuali force)."""
    now_ = time.time()
    if not force and now_ - _last_prog.get(session_id, 0) < 0.25:
        return
    _last_prog[session_id] = now_
    emit(session_id, "progress", stage=stage, pct=round(max(0.0, min(100.0, pct)), 1), detail=detail)


def events_since(session_id, seq, timeout=15.0):
    with _cond:
        lst = _events.get(session_id, [])
        out = [e for e in lst if e["seq"] >= seq]
        if not out:
            _cond.wait(timeout)
            lst = _events.get(session_id, [])
            out = [e for e in lst if e["seq"] >= seq]
        return out


def log_line(session_id, text):
    safe_text = redact_secrets(text)
    emit(session_id, "log", text=safe_text)
    s = db.one("SELECT output_dir FROM sessions WHERE id=?", (session_id,))
    if s:
        try:
            p = work_dir(session_id, s["output_dir"])
            p.mkdir(parents=True, exist_ok=True)
            with open(p / "pipeline.log", "a", encoding="utf-8") as f:
                f.write(f"{datetime.now():%H:%M:%S} {safe_text}\n")
        except OSError:
            pass


# ---------- path ----------

def output_root() -> Path:
    d = db.get_settings().get("output_dir")
    return Path(d) if d else DEFAULT_OUTPUT


def work_dir(session_id, output_dir) -> Path:
    return Path(output_dir) / ".work" / session_id


def result_dir(session) -> Path:
    # tanggal lokal laptop (created_at disimpan UTC)
    created = datetime.fromisoformat(session["created_at"].replace("Z", "+00:00")).astimezone().strftime("%Y-%m-%d")
    return Path(session["output_dir"]) / f"{created} {safe_name(session['title'] or 'video', 50)} ({session['id'][:4]})"


# ---------- API dipanggil server ----------

def _ensure_output_dir(requested: str | None, st: dict) -> Path:
    """Pastikan folder hasil bisa ditulis; jika folder default diblokir (mis. Controlled Folder Access), fallback ke DATA/output."""
    custom = bool(requested or st.get("output_dir"))
    target = Path(requested or st.get("output_dir") or DEFAULT_OUTPUT)

    def _try_dir(p: Path):
        p.mkdir(parents=True, exist_ok=True)
        probe_f = p / ".klipku-write-test"
        probe_f.write_text("ok", encoding="utf-8")
        probe_f.unlink(missing_ok=True)

    try:
        _try_dir(target)
        return target
    except OSError as e:
        if not custom:
            fallback = DATA / "output"
            try:
                _try_dir(fallback)
                return fallback
            except OSError:
                pass
        raise ValueError(
            f"Folder hasil tidak bisa ditulis ({target}): {e}. Buka Pengaturan → Folder hasil → Ganti ke folder lain."
        ) from None


def create_session(params: dict) -> dict:
    st = db.get_settings()
    sid = db.new_id()
    out = _ensure_output_dir(params.get("output_dir"), st)
    src_type = "url" if params.get("url") else "file"
    provider = params.get("provider") or st.get("provider") or "groq"
    model = params.get("model") or st.get("model") or "openai/gpt-oss-120b"
    tmode = params.get("transcribe_mode") or st.get("transcribe_mode") or "online"
    if tmode not in ("offline", "online"):
        tmode = "online"
    clip_count = max(1, min(10, int(params.get("clip_count") or st.get("clip_count") or 5)))
    clip_dur = params.get("clip_duration") or st.get("clip_duration") or "30-60"
    if clip_dur not in ("30", "60", "90", "30-60", "60-90"):
        clip_dur = "30-60"
    db.exec_(
        "INSERT INTO sessions(id, source_type, source_url, source_path, title, provider, model, transcribe_mode, "
        "clip_count, clip_duration, stage, output_dir, language, created_at, updated_at) "
        "VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        (
            sid, src_type, params.get("url"), params.get("file_path"),
            Path(params["file_path"]).stem if src_type == "file" else None,
            provider, model, tmode, clip_count, clip_dur, "queued", str(out),
            params.get("language"), db.now(), db.now(),
        ),
    )
    sub_lang = (params.get("subtitle_lang") or "").strip().lower()
    if sub_lang not in ("", "id", "en", "ms", "ja", "ko"):
        sub_lang = ""
    opts = {
        "format": params.get("format") or "face916",
        "resolution": params.get("resolution") or st.get("resolution") or "1080p",
        "subtitle_on": 1 if params.get("subtitle_on", True) else 0,
        "subtitle_lang": sub_lang,
        "gaming_split": float(params.get("gaming_split") or 0.40),
        "caption_style_id": params.get("caption_style_id") or st.get("caption_style_id") or styles.DEFAULT_ID,
        "title_overlay": 1 if params.get("title_overlay") else 0,
        "hook_clip_on": 1 if params.get("hook_clip_on") else 0,
        "prompt": (params.get("prompt") or "").strip()[:300],
        "compile_mode": 1 if params.get("compile_mode") else 0,
    }
    db.update("sessions", sid, {"opts": json.dumps(opts)})
    with _jobs_lock:
        _jobs[sid] = Job()
    _q.put(("pipeline", sid, opts))
    emit(sid, "stage", stage="queued")
    return db.one("SELECT * FROM sessions WHERE id=?", (sid,))


def retry(session_id):
    """Ulangi pipeline sesi yang gagal/dibatalkan dengan pilihan yang sama."""
    s = db.one("SELECT * FROM sessions WHERE id=?", (session_id,))
    if not s:
        raise ValueError("Sesi tidak ditemukan")
    opts = json.loads(s.get("opts") or "{}")
    st = db.get_settings()
    opts = {"format": "face916", "resolution": st["resolution"], "subtitle_on": 1, "subtitle_lang": "",
            "gaming_split": 0.40,
            "caption_style_id": st.get("caption_style_id") or styles.DEFAULT_ID, "title_overlay": 0,
            "hook_clip_on": 0, "prompt": "", "compile_mode": 0, **opts}
    # pakai pengaturan terbaru: biasanya user baru memperbaiki key/mode/provider sebelum Coba lagi
    with _jobs_lock:
        if session_id in _jobs:
            raise SessionBusy("Sesi ini masih dalam proses, tunggu hingga selesai.")
        db.update("sessions", session_id, {"stage": "queued", "error": None,
                                           "transcribe_mode": st["transcribe_mode"],
                                           "provider": st["provider"], "model": st["model"]})
        _jobs[session_id] = Job()
        emit(session_id, "stage", stage="queued")
        _q.put(("pipeline", session_id, opts))


class SessionBusy(RuntimeError):
    pass


def render_again(session_id, clip_ids=None):
    with _jobs_lock:
        if session_id in _jobs:
            raise SessionBusy("Sesi ini masih dalam proses, tunggu hingga selesai.")
        db.update("sessions", session_id, {"stage": "queued", "error": None})
        _jobs[session_id] = Job()
        _q.put(("render", session_id, {"clip_ids": clip_ids}))


def cancel(session_id):
    job = _jobs.get(session_id)
    if job:
        job.cancel()


def queue_variant(vid, attempt):
    _q.put(("variant", vid, {"attempt": attempt}))


def start_worker():
    threading.Thread(target=_worker, name="klipku-worker", daemon=True).start()


# ---------- worker ----------

def _worker():
    while True:
        kind, sid, opts = _q.get()
        if kind == "variant":
            import variants
            try:
                variants.run(sid, opts["attempt"])
            except Exception:
                traceback.print_exc()
            finally:
                _q.task_done()
            continue
        job = _jobs.get(sid) or Job()
        try:
            if kind == "pipeline":
                _run_pipeline(sid, opts, job)
            else:
                _run_render(sid, opts.get("clip_ids"), job)
        except Cancelled:
            db.update("sessions", sid, {"stage": "cancelled", "error": None})
            db.exec_("UPDATE clips SET status='cancelled' WHERE session_id=? AND status IN ('pending','tracking','rendering')", (sid,))
            emit(sid, "stage", stage="cancelled")
            log_line(sid, "Dibatalkan.")
        except Exception as e:  # noqa: BLE001
            msg = redact_secrets(str(e) or e.__class__.__name__)
            db.update("sessions", sid, {"stage": "error", "error": msg})
            emit(sid, "stage", stage="error", error=msg)
            log_line(sid, "ERROR " + msg + "\n" + traceback.format_exc()[-1500:])
        finally:
            with _jobs_lock:
                if _jobs.get(sid) is job:
                    _jobs.pop(sid)
            _q.task_done()


def _stage(sid, stage):
    db.update("sessions", sid, {"stage": stage})
    emit(sid, "stage", stage=stage)
    log_line(sid, f"== {stage}")


def _run_pipeline(sid, opts, job: Job):
    s = db.one("SELECT * FROM sessions WHERE id=?", (sid,))
    work = work_dir(sid, s["output_dir"])
    work.mkdir(parents=True, exist_ok=True)
    def ev(kind, **d):
        if kind == "progress":
            progress(sid, d["stage"], d.get("pct", 0), d.get("detail") or STAGE_DETAIL.get(d["stage"]))
        else:
            emit(sid, kind, **d)

    # 1. fetch
    _stage(sid, "fetch")
    heatmap = []
    if s["source_type"] == "url":
        st_cur = db.get_settings()
        ck_mode = st_cur.get("cookies_mode") or "off"
        ck_browser = st_cur.get("cookies_browser") or "firefox"
        if ck_mode == "file" and COOKIES_FILE.is_file():
            log_line(sid, "Cookies YouTube: file cookies.txt")
        elif ck_mode == "browser":
            log_line(sid, f"Cookies YouTube: browser {ck_browser}")
        got = download(
            s["source_url"], work, opts["resolution"], job, ev,
            language=s.get("language"),
            cookies_mode=ck_mode, cookies_browser=ck_browser, cookies_file=COOKIES_FILE,
        )
        src, title, heatmap = got["path"], got["title"], got.get("heatmap") or []
    else:
        src, title = Path(s["source_path"]), s["title"]
        if not src.exists():
            raise RuntimeError(f"File tidak ditemukan: {src}")
    info = probe(src)
    db.update("sessions", sid, {
        "source_path": str(src), "title": title, "duration_s": info["duration"],
        "width": info["width"], "height": info["height"], "fps": info["fps"],
        "heatmap": json.dumps(heatmap),
    })
    log_line(sid, f"Video: {title} | {info['width']}x{info['height']} | {info['duration']:.0f} detik"
                  + (f" | Heatmap YouTube: {len(heatmap)} segmen" if heatmap else ""))

    # 2. transcribe
    _stage(sid, "transcribe")
    if s["transcribe_mode"] == "offline":
        from whisper_local import transcribe_offline
        tr = transcribe_offline(src, info["duration"], db.get_settings().get("whisper_model") or "small",
                                s["language"], job, ev)
    else:
        tr = transcribe_online(src, info["duration"], work, keys.get("groq"), s["language"], job, ev)
    db.exec_("INSERT OR REPLACE INTO transcripts(session_id, engine, words, segments, created_at) VALUES(?,?,?,?,?)",
             (sid, tr["engine"], json.dumps(tr["words"]), json.dumps(tr["segments"]), db.now()))
    if tr.get("language") and not s["language"]:
        db.update("sessions", sid, {"language": tr["language"]})
    log_line(sid, f"Transkrip: {len(tr['words'])} kata")

    # 3. detect
    _stage(sid, "detect")
    prompt = (opts.get("prompt") or "").strip()
    compile_mode = bool(opts.get("compile_mode"))
    if prompt or compile_mode:
        log_line(sid, ("Mode kompilasi (1 klip)" if compile_mode else "Fokus momen")
                      + (f": {prompt}" if prompt else ""))
    found = detect(tr, info["duration"], s["clip_count"], s["clip_duration"],
                   s["provider"], s["model"], keys.get(s["provider"]), job, ev,
                   heatmap=heatmap, prompt=prompt, compile_mode=compile_mode)
    db.exec_("DELETE FROM clips WHERE session_id=?", (sid,))
    for rank, c in enumerate(found, 1):
        db.exec_(
            "INSERT INTO clips(id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, "
            "heat_score, reason, hook_title, social_caption, format, subtitle_on, gaming_split, resolution, status, caption_style_id, "
            "title_overlay, hook_clip_on, peak_s, segments, created_at, updated_at) "
            "VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            (db.new_id(), sid, rank, c["start_s"], c["end_s"], c["score_total"], c["score_hook"], c["score_flow"],
             c["score_value"], c.get("heat_score", 0), c["reason"], c["hook_title"], c.get("social_caption", ""),
             opts["format"], opts["subtitle_on"], opts["gaming_split"], opts["resolution"], "pending", opts["caption_style_id"],
             opts["title_overlay"], opts.get("hook_clip_on", 0), c.get("peak_s"),
             json.dumps(c.get("segments") or [], ensure_ascii=False), db.now(), db.now()),
        )
    log_line(sid, f"Momen ditemukan: {len(found)}")
    sub_lang = (opts.get("subtitle_lang") or "").strip().lower()
    if sub_lang and opts.get("subtitle_on"):
        from translate import TARGET_LANGUAGES, translate_clip_words
        if sub_lang in TARGET_LANGUAGES:
            clip_rows = db.all_("SELECT * FROM clips WHERE session_id=? ORDER BY rank", (sid,))
            log_line(sid, f"Menerjemahkan subtitle ke {TARGET_LANGUAGES[sub_lang]} ({len(clip_rows)} klip)")
            for ci, crow in enumerate(clip_rows):
                job.check()
                progress(sid, "detect", round(90 + (ci / max(1, len(clip_rows))) * 10, 1),
                         f"Menerjemahkan subtitle klip {ci + 1} dari {len(clip_rows)}", force=True)
                try:
                    segs = clip_segments(crow, info["duration"])
                    res_tr = translate_clip_words(
                        tr["words"], segs, sub_lang,
                        s["provider"], s["model"], keys.get(s["provider"]), job,
                        hook_title=crow["hook_title"],
                    )
                    upd = {}
                    if res_tr["overrides"]:
                        upd["caption_overrides"] = json.dumps(res_tr["overrides"], ensure_ascii=False)
                    if res_tr.get("hook_title"):
                        upd["hook_title"] = res_tr["hook_title"]
                    if upd:
                        db.update("clips", crow["id"], upd)
                except Cancelled:
                    raise
                except Exception as e:  # noqa: BLE001
                    log_line(sid, f"Klip {crow['rank']}: terjemahan subtitle dilewati ({e}), pakai teks asli.")
    emit(sid, "clips")

    # 4. render
    _run_render(sid, None, job, info)


def _run_render(sid, clip_ids, job: Job, info=None):
    s = db.one("SELECT * FROM sessions WHERE id=?", (sid,))
    tr = db.one("SELECT words FROM transcripts WHERE session_id=?", (sid,))
    if not tr:
        raise RuntimeError("Transkrip sesi ini tidak ada")
    words = json.loads(tr["words"])
    clips = db.all_("SELECT * FROM clips WHERE session_id=? ORDER BY rank", (sid,))
    if clip_ids:
        clips = [c for c in clips if c["id"] in clip_ids]
    _stage(sid, "render")
    src = Path(s["source_path"])
    if not src.exists():
        raise RuntimeError(f"Video sumber sudah tidak ada: {src}")
    # Older sessions stored coded dimensions. Rebuild tracks made from stretched frames.
    info = info or probe(src)
    if (s["width"], s["height"]) != (info["width"], info["height"]):
        with db.conn() as conn:
            conn.execute("DELETE FROM crop_tracks WHERE clip_id IN (SELECT id FROM clips WHERE session_id=?)", (sid,))
            conn.execute("UPDATE sessions SET width=?, height=?, updated_at=? WHERE id=?",
                         (info["width"], info["height"], db.now(), sid))
        s.update(width=info["width"], height=info["height"])
    work = work_dir(sid, s["output_dir"])
    work.mkdir(parents=True, exist_ok=True)
    res = result_dir(s)
    res.mkdir(parents=True, exist_ok=True)
    for i, c in enumerate(clips):
        job.check()
        db.update("clips", c["id"], {"status": "rendering", "error": None})
        emit(sid, "clip", id=c["id"], status="rendering")
        n = len(clips)
        label = f"Klip {i + 1} dari {n}"
        manual_gaming = c["format"] == "gaming916" and json.loads(c.get("gaming_crop") or "{}").get("mode") == "manual"
        use_track = bool(c["face_tracking"]) and c["format"] in TRACKED and not manual_gaming
        track_row = db.one("SELECT path FROM crop_tracks WHERE clip_id=?", (c["id"],)) if use_track else None
        needs_track = use_track and read_tracking_cache(
            track_row["path"] if track_row else None, c["format"], clip_segments(c, s.get("duration_s"))
        ) is None
        split = 0.35 if needs_track else 0.0

        def track_prog(frac, i=i, n=n, label=label, split=split):
            progress(sid, "render", (i + frac * split) * 100 / n, f"{label} · mencari wajah")

        def enc_prog(frac, i=i, n=n, label=label, split=split):
            progress(sid, "render", (i + split + frac * (1 - split)) * 100 / n, f"{label} · render")

        progress(sid, "render", i * 100 / n, f"{label} · {'mencari wajah' if needs_track else 'render'}", force=True)
        out = res / f"{c['rank']:02d} - {safe_name(c['hook_title'], 60)}.mp4"
        old = c.get("output_path")
        try:
            t0 = time.time()
            analysis = None
            if use_track:
                analysis = _analysis(sid, s, c, src, job, track_prog)
                db.update("clips", c["id"], {"status": "rendering"})
                emit(sid, "clip", id=c["id"], status="rendering")
            thumb = render_clip(src, s["width"], s["height"], c, words, out, work, job,
                                style=styles.get(c["caption_style_id"]), analysis=analysis,
                                watermark=watermark_settings(), on_progress=enc_prog,
                                source_dur=s.get("duration_s"))
            if old and old != str(out) and Path(old).exists():
                Path(old).unlink(missing_ok=True)
            db.update("clips", c["id"], {"status": "done", "output_path": str(out), "thumb_path": str(thumb)})
            emit(sid, "clip", id=c["id"], status="done")
            log_line(sid, f"Klip {c['rank']} selesai ({time.time() - t0:.0f} dtk): {out.name}")
        except Cancelled:
            raise
        except Exception as e:  # noqa: BLE001  satu klip gagal tidak membatalkan yang lain
            db.update("clips", c["id"], {"status": "failed", "error": str(e)[-500:]})
            emit(sid, "clip", id=c["id"], status="failed", error=str(e)[-300:])
            log_line(sid, f"Klip {c['rank']} gagal: {e}")
    progress(sid, "render", 100, f"{len(clips)} klip selesai", force=True)
    counts = db.one("SELECT COUNT(*) AS total, SUM(status='failed') AS failed "
                    "FROM clips WHERE session_id=?", (sid,))
    failed, total = counts["failed"] or 0, counts["total"]
    if failed and failed == total:
        db.update("sessions", sid, {"stage": "error", "error": f"Semua {failed} klip gagal dirender"})
        emit(sid, "stage", stage="error", error=f"Semua {failed} klip gagal dirender")
        log_line(sid, f"ERROR: semua {failed} klip gagal.")
    elif failed:
        db.update("sessions", sid, {"stage": "done", "error": f"{failed} dari {total} klip gagal"})
        emit(sid, "stage", stage="done", failed=failed)
        log_line(sid, f"Selesai dengan {failed} dari {total} klip gagal.")
    else:
        db.update("sessions", sid, {"stage": "done", "error": None})
        emit(sid, "stage", stage="done", failed=0)
        log_line(sid, "Selesai.")


TRACKED = {"face916", "square", "gaming916"}
STAGE_DETAIL = {"fetch": "Mengunduh video", "transcribe": "Mengubah suara jadi teks", "detect": "AI membaca transkrip"}
WATERMARK_IMG = DATA / "watermark.png"
BGM_AUDIO = DATA / "bgm.mp3"


def watermark_settings():
    wm = dict(db.get_settings().get("watermark") or {})
    wm["image"] = str(WATERMARK_IMG)
    return wm


def read_tracking_cache(raw, fmt, segments):
    if not raw:
        return None
    try:
        analysis = json.loads(raw)
    except (ValueError, TypeError):
        return None
    if not isinstance(analysis, dict):
        return None
    if fmt == "gaming916" and len(segments) > 1:
        cameras = analysis.get("facecams")
        if (not isinstance(cameras, list) or len(cameras) != len(segments)
                or any(not isinstance(camera, dict) or not {"s", "e", "facecam"} <= camera.keys()
                       for camera in cameras)):
            return None
    return analysis


def _analysis(sid, s, c, src, job, on_progress=None):
    """Ambil analisis wajah dari cache, atau hitung (status klip: tracking)."""
    timeline = clip_segments(c, s.get("duration_s"))
    with db.conn() as conn:
        conn.execute("BEGIN")
        current = db.one("SELECT * FROM clips WHERE id=?", (c["id"],))
        row = db.one("SELECT path FROM crop_tracks WHERE clip_id=?", (c["id"],))
        if row and current and clip_segments(current, s.get("duration_s")) == timeline:
            cached = read_tracking_cache(row["path"], c["format"], timeline)
            if cached is not None:
                return cached
    db.update("clips", c["id"], {"status": "tracking"})
    emit(sid, "clip", id=c["id"], status="tracking")
    t0 = time.time()
    a = compute_analysis(sid, s, c, src, job, on_progress)
    if a is None:
        return None
    with db.conn() as conn:
        conn.execute("BEGIN IMMEDIATE")
        current = db.one("SELECT * FROM clips WHERE id=?", (c["id"],))
        if current and clip_segments(current, s.get("duration_s")) == timeline:
            conn.execute(
                "INSERT OR REPLACE INTO crop_tracks(clip_id, mode, path, shots, created_at) VALUES(?,?,?,?,?)",
                (c["id"], "auto", json.dumps(a), json.dumps([sh["s"] for sh in a["shots"]]), db.now()))
    n2 = sum(1 for sh in a["shots"] if len(sh["tracks"]) >= 2)
    log_line(sid, f"Klip {c['rank']}: {len(a['shots'])} shot, {n2} shot 2 orang, "
                  f"facecam {'ketemu' if a.get('facecam') else 'tidak ketemu'} ({time.time() - t0:.0f} dtk)")
    return a


def analyze_segments(src, width, height, fps, segs, job, on_progress=None):
    """Analyze faces and shots across clip segments without reading or writing DB state."""
    if len(segs) == 1:
        ss, se = segs[0]
        return analyze(src, ss, se - ss, width, height, job, fps or 30.0, on_progress)
    # Hook 5 detik di depan + segmen cerita utama: analisis keduanya lalu gabungkan timeline shot
    tot = sum(max(0.1, se - ss) for ss, se in segs)
    shots, samples, fc = [], 0, None
    facecams = []
    offset = 0.0
    for ss, se in segs:
        d = max(0.1, se - ss)
        sub_cb = (lambda frac, off=offset, d=d: on_progress((off + frac * d) / tot)) if on_progress else None
        part = analyze(src, ss, d, width, height, job, fps or 30.0, sub_cb)
        for sh in part["shots"]:
            shots.append({**sh, "s": round(sh["s"] + offset, 4), "e": round(sh["e"] + offset, 4)})
        facecams.append({"s": offset, "e": offset + d, "facecam": part.get("facecam")})
        samples += part.get("samples", 0)
        if part.get("facecam"):
            fc = part["facecam"]
        offset += d
    return {"shots": shots, "facecam": fc, "facecams": facecams, "samples": samples}


def compute_analysis(sid, s, c, src, job, on_progress=None):
    segs = clip_segments(c, s.get("duration_s"))
    try:
        return analyze_segments(src, s["width"], s["height"], s["fps"] or 30.0, segs, job, on_progress)
    except Cancelled:
        raise
    except Exception as e:  # noqa: BLE001  tracking gagal: render tetap jalan dengan crop tengah
        log_line(sid, f"Klip {c['rank']}: deteksi wajah gagal ({e}), pakai crop tengah.")
        return None


def cleanup_work(session_id):
    s = db.one("SELECT output_dir FROM sessions WHERE id=?", (session_id,))
    if s:
        shutil.rmtree(work_dir(session_id, s["output_dir"]), ignore_errors=True)
