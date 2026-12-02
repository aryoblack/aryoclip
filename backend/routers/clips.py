"""Endpoint klip, framing preview, words/timeline, terjemahan, subtitle export, dan media klip."""
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
import threading
from typing import Annotated, Literal

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse, Response
from pydantic import BaseModel, Field

import db
import keys
import pipeline
import styles
from routers.sessions import FORMATS, GamingSplit
from variants import Format, Resolution

router = APIRouter(tags=["Clips & Subtitles"])


def _clean_rect(v):
    if not isinstance(v, (list, tuple)) or len(v) != 4:
        return None
    try:
        x, y, w, h = [float(z) for z in v]
    except (TypeError, ValueError):
        return None
    if not all(math.isfinite(z) for z in (x, y, w, h)):
        return None
    w = max(0.05, min(1.0, w))
    h = max(0.05, min(1.0, h))
    x = max(0.0, min(1.0 - w, x))
    y = max(0.0, min(1.0 - h, y))
    return [round(x, 5), round(y, 5), round(w, 5), round(h, 5)]


def _clean_gaming_crop(raw) -> str:
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except ValueError:
            raw = {}
    if not isinstance(raw, dict):
        return "{}"
    mode = "manual" if raw.get("mode") == "manual" else "auto"
    out: dict = {"mode": mode}
    for key in ("swap", "gameplay_fit"):
        if raw.get(key) is True:
            out[key] = True
    if raw.get("no_facecam") == "fit":
        out["no_facecam"] = "fit"
    for k in ("facecam", "gameplay"):
        rect = _clean_rect(raw.get(k))
        if rect:
            out[k] = rect
    return json.dumps(out)


def _clean_segments(raw, max_dur: float | None = None) -> list[dict]:
    if not isinstance(raw, list):
        return []
    out = []
    for item in raw[:30]:
        if not isinstance(item, dict):
            continue
        try:
            s, e = float(item["s"]), float(item["e"])
        except (KeyError, TypeError, ValueError):
            continue
        if not math.isfinite(s) or not math.isfinite(e):
            continue
        s, e = max(0.0, s), max(0.0, e)
        if max_dur and max_dur > 0:
            s = min(s, max_dur)
            e = min(e, max_dur)
        if e - s < 0.5:
            continue
        note = str(item.get("note") or "")[:80].strip()
        out.append({"s": round(s, 3), "e": round(e, 3), "note": note})
    return out


class ShotCropIn(BaseModel):
    s: Annotated[float, Field(ge=0, allow_inf_nan=False)]
    e: Annotated[float, Field(gt=0, allow_inf_nan=False)]
    x: Annotated[float, Field(ge=0, le=1, allow_inf_nan=False)]
    y: Annotated[float, Field(ge=0, le=1, allow_inf_nan=False)]
    zoom: Annotated[float, Field(ge=1, le=3, allow_inf_nan=False)]


class FramingIn(BaseModel):
    shots: list[ShotCropIn] = Field(default_factory=list, max_length=150)
    mode: Literal["auto", "fit", "fill"] = "auto"
    x: Annotated[float, Field(ge=0, le=1, allow_inf_nan=False)] = 0.5
    y: Annotated[float, Field(ge=0, le=1, allow_inf_nan=False)] = 0.5
    zoom: Annotated[float, Field(ge=1, le=3, allow_inf_nan=False)] = 1
    background: Literal["black", "solid", "blur"] | None = None
    color: Annotated[str, Field(pattern=r"^#[0-9A-Fa-f]{6}$")] = "#000000"
    blur: Annotated[int, Field(ge=2, le=48)] = 24
    dim: Annotated[float, Field(ge=0, le=0.5, allow_inf_nan=False)] = 0.08


class ClipPatch(BaseModel):
    caption_style_id: str | None = None
    caption_overrides: dict[str, str] | None = None
    title_overlay: bool | None = None
    hook_clip_on: bool | None = None
    peak_s: float | None = None
    segments: list[dict] | None = None
    hook_title: str | None = None
    social_caption: str | None = None
    face_tracking: bool | None = None
    format: Format | None = None
    subtitle_on: bool | None = None
    resolution: Resolution | None = None
    gaming_split: GamingSplit | None = None
    gaming_crop: dict | None = None
    format_options: dict[Format, FramingIn] | None = None
    start_s: float | None = None
    end_s: float | None = None


@router.patch("/clips/{cid}")
def patch_clip(cid: str, body: ClipPatch):
    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    sess = db.one("SELECT duration_s FROM sessions WHERE id=?", (c["session_id"],))
    max_dur = float(sess["duration_s"]) if sess and sess.get("duration_s") else None
    data = body.model_dump(exclude_unset=True)
    for key in ("start_s", "end_s"):
        if key in data and (data[key] is None or not math.isfinite(data[key])):
            raise HTTPException(400, "Waktu mulai dan akhir klip harus valid")
    if data.get("peak_s") is not None and not math.isfinite(data["peak_s"]):
        raise HTTPException(400, "Posisi hook harus valid")
    if any(k in data and data[k] is None for k in ("resolution", "gaming_split")):
        raise HTTPException(400, "Resolusi dan tinggi facecam wajib diisi")
    if "format" in data and data["format"] not in FORMATS:
        raise HTTPException(400, "format tidak dikenal")
    if "subtitle_on" in data:
        data["subtitle_on"] = 1 if data["subtitle_on"] else 0
    if "face_tracking" in data:
        data["face_tracking"] = 1 if data["face_tracking"] else 0
    if "title_overlay" in data:
        data["title_overlay"] = 1 if data["title_overlay"] else 0
    if "hook_clip_on" in data:
        data["hook_clip_on"] = 1 if data["hook_clip_on"] else 0
    if "peak_s" in data and data["peak_s"] is not None:
        pk = max(0.0, round(float(data["peak_s"]), 3))
        if max_dur and max_dur > 0:
            pk = min(pk, max_dur)
        data["peak_s"] = pk
    if "format_options" in data:
        data["format_options"] = json.dumps(data["format_options"] or {})
    if "gaming_crop" in data:
        data["gaming_crop"] = _clean_gaming_crop(data["gaming_crop"])
    if "caption_overrides" in data:
        clean = {str(int(k)): str(v)[:60] for k, v in (data["caption_overrides"] or {}).items()
                 if k.isascii() and k.isdecimal() and len(k) < 12}
        data["caption_overrides"] = json.dumps(clean, ensure_ascii=False)
    if data.get("caption_style_id") and not db.one("SELECT id FROM caption_styles WHERE id=?",
                                                    (data["caption_style_id"],)):
        raise HTTPException(400, "preset caption tidak ada")
    if "hook_title" in data:
        data["hook_title"] = (data["hook_title"] or "").strip()[:100] or c["hook_title"]
    if "social_caption" in data:
        data["social_caption"] = (data["social_caption"] or "").strip()[:500]
    if "segments" in data:
        segs = _clean_segments(data["segments"] or [], max_dur=max_dur)
        if data["segments"] and not segs:
            raise HTTPException(400, "Minimal 1 potongan segmen valid (>= 0.5 detik)")
        data["segments"] = json.dumps(segs, ensure_ascii=False)
        if segs:
            if sum(x["e"] - x["s"] for x in segs) < 1.5:
                raise HTTPException(400, "Total durasi potongan minimal 1.5 detik")
            data["start_s"] = min(x["s"] for x in segs)
            data["end_s"] = max(max(x["e"] for x in segs), data["start_s"] + 0.5)
    elif "start_s" in data or "end_s" in data:
        s_ = round(max(0.0, float(data.get("start_s", c["start_s"]))), 3)
        e_ = round(max(0.0, float(data.get("end_s", c["end_s"]))), 3)
        if max_dur and max_dur > 0:
            s_ = min(s_, max(0.0, max_dur - 3.0))
            e_ = min(e_, max_dur)
        if e_ - s_ < 3.0:
            raise HTTPException(400, "Durasi klip minimal 3 detik")
        data["start_s"] = s_
        data["end_s"] = e_
    with db.conn() as conn:
        conn.execute("BEGIN IMMEDIATE")
        current = db.one("SELECT * FROM clips WHERE id=?", (cid,))
        if not current:
            raise HTTPException(404, "klip tidak ada")
        if pipeline.clip_segments(current, max_dur) != pipeline.clip_segments({**current, **data}, max_dur):
            conn.execute("DELETE FROM crop_tracks WHERE clip_id=?", (cid,))
        db.update("clips", cid, data, transaction=conn)
        return db.one("SELECT * FROM clips WHERE id=?", (cid,))


class LayoutIn(BaseModel):
    format: Format
    face_tracking: bool
    gaming_split: GamingSplit = 0.40
    gaming_crop: dict = Field(default_factory=dict)
    format_options: dict[Format, FramingIn] = Field(default_factory=dict)
    start_s: float
    end_s: float
    segments: list[dict] = Field(default_factory=list)
    hook_clip_on: bool = False
    peak_s: float | None = None


@router.post("/clips/{cid}/layout")
def clip_layout(cid: str, body: LayoutIn):
    from render import clip_segments, format_layout, out_size

    row = db.one("SELECT c.*, s.width, s.height, s.duration_s, t.path AS analysis "
                 "FROM clips c JOIN sessions s ON s.id=c.session_id LEFT JOIN crop_tracks t ON t.clip_id=c.id "
                 "WHERE c.id=?", (cid,))
    if not row:
        raise HTTPException(404, "klip tidak ada")
    sw, sh = row["width"], row["height"]
    if not sw or not sh:
        raise HTTPException(409, "Ukuran video sumber belum tersedia")
    draft = {**row, **body.model_dump(), "segments": json.dumps(_clean_segments(body.segments, row["duration_s"]))}
    tracked = (body.face_tracking and body.format in pipeline.TRACKED
               and not (body.format == "gaming916" and body.gaming_crop.get("mode") == "manual"))
    analysis = None
    if tracked and row["analysis"] and clip_segments(draft, row["duration_s"]) == clip_segments(row, row["duration_s"]):
        analysis = pipeline.read_tracking_cache(row["analysis"], body.format, clip_segments(draft, row["duration_s"]))
    W, H = out_size(body.format, row["resolution"])
    return {"width": W, "height": H, "source_width": sw, "source_height": sh,
            "provisional": tracked and analysis is None,
            "shots": format_layout(body.format, sw, sh, W, H, body.gaming_split, analysis, json.loads(_clean_gaming_crop(body.gaming_crop)),
                                   framing=body.model_dump()["format_options"].get(body.format))}


class PreviewIn(ClipPatch):
    timestamp: Annotated[float, Field(ge=0, allow_inf_nan=False)] = 0


_preview_slot = threading.BoundedSemaphore(1)
PREVIEW_ANALYSIS_MAX_S = 120.0
PREVIEW_ANALYSIS_MAX_SEGMENTS = 12
PREVIEW_ANALYSIS_TIMEOUT_S = 12.0


def _server_attr(name: str, default):
    import sys
    srv = sys.modules.get("server")
    return getattr(srv, name, default) if srv is not None else default


def _preview_analysis(src: Path, info: dict, segs: list[tuple[float, float]]) -> dict | None:
    """Run bounded on-demand face/shot analysis for an eligible draft timeline without touching DB."""
    from proc import Cancelled, Job

    max_segs = _server_attr("PREVIEW_ANALYSIS_MAX_SEGMENTS", PREVIEW_ANALYSIS_MAX_SEGMENTS)
    max_s = _server_attr("PREVIEW_ANALYSIS_MAX_S", PREVIEW_ANALYSIS_MAX_S)
    timeout_s = _server_attr("PREVIEW_ANALYSIS_TIMEOUT_S", PREVIEW_ANALYSIS_TIMEOUT_S)
    total_s = sum(max(0.0, se - ss) for ss, se in segs)
    if not segs or len(segs) > max_segs or total_s > max_s:
        return None
    job = Job()
    timer = threading.Timer(timeout_s, job.cancel)
    timer.daemon = True
    timer.start()
    try:
        return pipeline.analyze_segments(src, info["width"], info["height"], info.get("fps") or 30.0, segs, job)
    except (Cancelled, OSError, RuntimeError, ImportError, ValueError):
        return None
    except Exception:  # noqa: BLE001
        return None
    finally:
        timer.cancel()


@router.post("/clips/{cid}/preview")
def clip_preview(cid: str, body: PreviewIn):
    from proc import Job, probe
    from render import clip_segments, render_preview

    row = db.one("SELECT c.*, s.source_path, s.width, s.height, s.duration_s, t.path AS analysis, tr.words "
                 "FROM clips c JOIN sessions s ON s.id=c.session_id LEFT JOIN crop_tracks t ON t.clip_id=c.id "
                 "LEFT JOIN transcripts tr ON tr.session_id=c.session_id WHERE c.id=?", (cid,))
    if not row:
        raise HTTPException(404, "klip tidak ada")
    src = Path(row["source_path"] or "")
    if not src.is_file():
        raise HTTPException(404, "Video sumber sudah tidak tersedia")
    draft = {**row, **body.model_dump(exclude_none=True, exclude={"timestamp"})}
    for key in ("start_s", "end_s", "peak_s"):
        if draft.get(key) is not None and not math.isfinite(draft[key]):
            raise HTTPException(400, "Waktu klip tidak valid")
    duration = row["duration_s"]
    if body.segments is not None:
        draft["segments"] = json.dumps(_clean_segments(body.segments, duration))
    if body.caption_overrides is not None:
        draft["caption_overrides"] = json.dumps(body.caption_overrides)
    if body.format_options is not None:
        draft["format_options"] = json.dumps(draft["format_options"])
    if body.gaming_crop is not None:
        draft["gaming_crop"] = _clean_gaming_crop(body.gaming_crop)
    if duration is not None and not 0 <= draft["start_s"] < draft["end_s"] <= duration:
        raise HTTPException(400, "Rentang klip di luar video sumber")

    if not _preview_slot.acquire(blocking=False):
        raise HTTPException(409, "Preview lain sedang diproses")
    try:
        info = probe(src)
        analysis = None
        gc_mode = json.loads(draft.get("gaming_crop") or "{}").get("mode")
        framing = json.loads(draft.get("format_options") or "{}").get(draft["format"]) or {}
        tracked = (
            draft["format"] in pipeline.TRACKED
            and bool(draft["face_tracking"])
            and (
                gc_mode != "manual"
                if draft["format"] == "gaming916"
                else framing.get("mode", "auto") == "auto"
            )
        )
        segs = clip_segments(draft, duration)
        if (tracked and row["analysis"] and
                (info["width"], info["height"]) == (row["width"], row["height"]) and
                segs == clip_segments(row, duration)):
            analysis = pipeline.read_tracking_cache(row["analysis"], draft["format"], segs)
        if tracked and analysis is None:
            pa_fn = _server_attr("_preview_analysis", _preview_analysis)
            analysis = pa_fn(src, info, segs)
        with TemporaryDirectory(prefix="aryoclip-preview-") as tmp:
            image = render_preview(src, info["width"], info["height"], draft, json.loads(row["words"] or "[]"),
                                   body.timestamp, Path(tmp), Job(), styles.get(draft["caption_style_id"]),
                                   analysis, pipeline.watermark_settings(), duration)
    except (OSError, RuntimeError) as exc:
        raise HTTPException(422, f"Preview gagal: {exc}") from exc
    finally:
        _preview_slot.release()
    provisional = str(tracked and analysis is None).lower()
    return Response(image, media_type="image/jpeg", headers={
        "Cache-Control": "no-store",
        "X-AryoClip-Provisional": provisional,
        "X-Klipku-Provisional": provisional,
    })


class SessionGamingCropIn(BaseModel):
    gaming_crop: dict
    gaming_split: GamingSplit | None = None
    set_format: bool = True


@router.put("/sessions/{sid}/gaming-crop")
def apply_session_gaming_crop(sid: str, body: SessionGamingCropIn):
    if not db.one("SELECT id FROM sessions WHERE id=?", (sid,)):
        raise HTTPException(404, "sesi tidak ada")
    gc = _clean_gaming_crop(body.gaming_crop)
    upd = {"gaming_crop": gc}
    if body.gaming_split is not None:
        upd["gaming_split"] = max(0.25, min(0.60, float(body.gaming_split)))
    if body.set_format:
        upd["format"] = "gaming916"
    clips = db.all_("SELECT id FROM clips WHERE session_id=?", (sid,))
    for c in clips:
        db.update("clips", c["id"], upd)
    return {"ok": True, "updated": len(clips)}


@router.post("/clips/{cid}/render")
def render_clip(cid: str):
    c = db.one("SELECT session_id FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    try:
        pipeline.render_again(c["session_id"], [cid])
    except pipeline.SessionBusy as exc:
        raise HTTPException(409, str(exc)) from exc
    return {"ok": True}


@router.get("/clips/{cid}/words")
def clip_words(cid: str, start_s: float | None = None, end_s: float | None = None, segments: str | None = None,
               hook_clip_on: bool | None = None, peak_s: float | None = None):
    from render import clip_segments

    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT width, height, duration_s FROM sessions WHERE id=?", (c["session_id"],))
    max_dur = float(s["duration_s"]) if s and s.get("duration_s") else None
    preview = dict(c)
    if start_s is not None and math.isfinite(start_s):
        preview["start_s"] = max(0.0, float(start_s))
    if end_s is not None and math.isfinite(end_s):
        preview["end_s"] = max(preview["start_s"] + 0.5, float(end_s))
    if max_dur and max_dur > 0:
        preview["end_s"] = min(preview["end_s"], max_dur)
        preview["start_s"] = min(preview["start_s"], max(0.0, preview["end_s"] - 0.5))
    if segments is not None:
        try:
            raw_segs = json.loads(segments)
        except ValueError:
            raw_segs = []
        preview["segments"] = json.dumps(_clean_segments(raw_segs, max_dur=max_dur), ensure_ascii=False)
    if hook_clip_on is not None:
        preview["hook_clip_on"] = 1 if hook_clip_on else 0
    if peak_s is not None and math.isfinite(peak_s):
        pk = max(0.0, float(peak_s))
        if max_dur and max_dur > 0:
            pk = min(pk, max_dur)
        preview["peak_s"] = pk

    tr = db.one("SELECT words FROM transcripts WHERE session_id=?", (c["session_id"],))
    tr_row = db.one("SELECT path FROM crop_tracks WHERE clip_id=?", (cid,))
    fc = None
    if tr_row:
        try:
            fc = json.loads(tr_row["path"]).get("facecam")
        except Exception:  # noqa: BLE001
            pass
    words = json.loads(tr["words"]) if tr else []
    segs = clip_segments(preview, max_dur)
    timeline = []
    out = []
    offset = 0.0
    for seg_i, (ss, se) in enumerate(segs):
        timeline.append({"s": round(ss, 3), "e": round(se, 3), "offset": round(offset, 3)})
        for i, w in enumerate(words):
            if w["e"] > ss and w["s"] < se:
                out.append({
                    "i": i, "orig": w["t"], "seg": seg_i,
                    "src_s": round(w["s"], 3),
                    "s": round(offset + max(0.0, w["s"] - ss), 3),
                    "e": round(offset + max(0.0, min(w["e"], se) - ss), 3),
                })
        offset += max(0.0, se - ss)
    return {
        "clip": c, "words": out, "timeline": timeline,
        "style": styles.get(c["caption_style_id"]),
        "source": s, "facecam": fc,
    }


class TitleIn(BaseModel):
    hint: str | None = None


@router.post("/clips/{cid}/regenerate-title")
def regenerate_title(cid: str, body: TitleIn):
    from detect import regenerate_titles
    from proc import Job
    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT provider, model FROM sessions WHERE id=?", (c["session_id"],))
    st = db.get_settings()
    provider = st["provider"] or s["provider"]
    model = st["model"] or s["model"]
    text = " ".join((w.get("orig") or w.get("t") or "") for w in clip_words(cid)["words"])
    try:
        titles = regenerate_titles(text, c["hook_title"], provider, model, keys.get(provider), Job(), body.hint)
    except RuntimeError as e:
        raise HTTPException(400, str(e)) from None
    return {"titles": titles}


@router.post("/clips/{cid}/social-caption")
def regenerate_social_caption_route(cid: str, body: TitleIn):
    from detect import regenerate_social_caption
    from proc import Job
    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT provider, model FROM sessions WHERE id=?", (c["session_id"],))
    st = db.get_settings()
    provider = st["provider"] or s["provider"]
    model = st["model"] or s["model"]
    text = " ".join((w.get("orig") or w.get("t") or "") for w in clip_words(cid)["words"])
    try:
        cap = regenerate_social_caption(text, c["hook_title"], provider, model, keys.get(provider), Job(), body.hint)
    except RuntimeError as e:
        raise HTTPException(400, str(e)) from None
    db.update("clips", cid, {"social_caption": cap})
    return {"social_caption": cap}


@router.post("/clips/{cid}/social-pack")
def generate_social_pack(cid: str):
    """Hasilkan paket caption + hashtag untuk YouTube Shorts, TikTok, dan Instagram Reels."""
    import ai_providers
    from proc import Job

    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT provider, model FROM sessions WHERE id=?", (c["session_id"],))
    st = db.get_settings()
    provider = st["provider"] or s["provider"]
    model = st["model"] or s["model"]
    title = c.get("hook_title") or "Klip Menarik"
    text = " ".join((w.get("orig") or w.get("t") or "") for w in clip_words(cid)["words"])[:1500]
    key = keys.get(provider)

    fallback = {
        "youtube_shorts": f"{title} #Shorts\n\nSimak poin pentingnya di video ini!\n#Shorts #YouTubeShorts #AryoClip",
        "tiktok": f"{title} 👀 Setuju nggak sama poin ini? Tulis di komentar!\n#fyp #viral #edukasi #aryoclip",
        "instagram_reels": f"{title}\n\nSimpan & bagikan ke temanmu yang butuh info ini.\n#reels #reelsindonesia #kontenkreator",
    }
    if not key and not ai_providers.get_provider(provider).spec.key_optional:
        combined = (
            f"[YouTube Shorts]\n{fallback['youtube_shorts']}\n\n"
            f"[TikTok]\n{fallback['tiktok']}\n\n"
            f"[Instagram Reels]\n{fallback['instagram_reels']}"
        )
        return {"platforms": fallback, "combined": combined, "source": "template"}

    try:
        prov = ai_providers.get_provider(provider)
        raw = prov.chat(
            model,
            key,
            "Balas JSON valid dengan kunci: youtube_shorts, tiktok, instagram_reels. "
            "Masing-masing berisi caption singkat menarik dalam bahasa yang sama dengan transkrip beserta hashtag relevan.",
            f"Judul: {title}\nTranskrip: {text}",
            Job(),
            json_mode=True,
        )
        parsed = json.loads(raw) if raw.strip().startswith("{") else {}
        pack = {
            "youtube_shorts": str(parsed.get("youtube_shorts") or fallback["youtube_shorts"]),
            "tiktok": str(parsed.get("tiktok") or fallback["tiktok"]),
            "instagram_reels": str(parsed.get("instagram_reels") or fallback["instagram_reels"]),
        }
    except Exception:  # noqa: BLE001
        pack = fallback

    combined = (
        f"[YouTube Shorts]\n{pack['youtube_shorts']}\n\n"
        f"[TikTok]\n{pack['tiktok']}\n\n"
        f"[Instagram Reels]\n{pack['instagram_reels']}"
    )
    return {"platforms": pack, "combined": combined, "source": "ai"}


@router.get("/clips/{cid}/subtitle")
def export_subtitle(cid: str, fmt: Literal["srt", "ass", "vtt"] = "srt", offset_s: float = 0.0, keywords: str = ""):
    from captions import build_ass, build_srt, build_vtt
    from fetch import safe_name
    from render import clip_segments, out_size
    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT duration_s FROM sessions WHERE id=?", (c["session_id"],))
    tr = db.one("SELECT words FROM transcripts WHERE session_id=?", (c["session_id"],))
    if not tr:
        raise HTTPException(404, "Transkrip tidak tersedia")
    words = json.loads(tr["words"] or "[]")
    overrides = json.loads(c.get("caption_overrides") or "{}")
    segs = clip_segments(c, float(s["duration_s"]) if s and s.get("duration_s") else None)
    st = styles.get(c["caption_style_id"])
    kw = [k.strip() for k in keywords.split(",") if k.strip()] or None
    if fmt == "ass":
        W, H = out_size(c["format"], c["resolution"])
        content = build_ass(
            words, c["start_s"], c["end_s"], W, H, style=st, overrides=overrides,
            segments=segs, offset_s=offset_s, highlight_keywords=kw,
        )
        media = "text/plain; charset=utf-8"
    elif fmt == "vtt":
        content = build_vtt(
            words, c["start_s"], c["end_s"], style=st, overrides=overrides,
            segments=segs, offset_s=offset_s, highlight_keywords=kw,
        )
        media = "text/vtt; charset=utf-8"
    else:
        content = build_srt(
            words, c["start_s"], c["end_s"], style=st, overrides=overrides,
            segments=segs, offset_s=offset_s, highlight_keywords=kw,
        )
        media = "text/plain; charset=utf-8"
    fname = f"{c['rank']:02d} - {safe_name(c['hook_title'], 60)}.{fmt}"
    return Response(
        content.encode("utf-8"),
        media_type=media,
        headers={"Content-Disposition": f'attachment; filename="{fname}"'},
    )


class TranslateIn(BaseModel):
    target_lang: str
    translate_title: bool = True
    start_s: float | None = None
    end_s: float | None = None
    segments: list[dict] | None = None


@router.post("/clips/{cid}/translate")
def translate_clip(cid: str, body: TranslateIn):
    from proc import Job
    from render import clip_segments
    from translate import TARGET_LANGUAGES, translate_clip_words

    lang = (body.target_lang or "").strip().lower()
    if lang not in TARGET_LANGUAGES:
        raise HTTPException(400, "Bahasa terjemahan tidak dikenal")
    c = db.one("SELECT * FROM clips WHERE id=?", (cid,))
    if not c:
        raise HTTPException(404, "klip tidak ada")
    s = db.one("SELECT provider, model, duration_s FROM sessions WHERE id=?", (c["session_id"],))
    tr = db.one("SELECT words FROM transcripts WHERE session_id=?", (c["session_id"],))
    if not tr:
        raise HTTPException(400, "Transkrip sesi ini tidak ditemukan")
    words = json.loads(tr["words"] or "[]")
    max_dur = float(s["duration_s"]) if s and s.get("duration_s") else None

    if body.segments is not None:
        cleaned = _clean_segments(body.segments, max_dur=max_dur)
        segs = [(x["s"], x["e"]) for x in cleaned]
    elif body.start_s is not None and body.end_s is not None:
        cs = max(0.0, float(body.start_s))
        ce = max(cs + 0.5, float(body.end_s))
        if max_dur and max_dur > 0:
            ce = min(ce, max_dur)
        segs = [(cs, ce)]
    else:
        segs = clip_segments(c, max_dur)

    if not segs:
        raise HTTPException(400, "Rentang klip tidak valid untuk diterjemahkan")

    st = db.get_settings()
    provider = st["provider"] or s["provider"]
    model = st["model"] or s["model"]
    try:
        res = translate_clip_words(
            words, segs, lang, provider, model, keys.get(provider), Job(),
            hook_title=c["hook_title"] if body.translate_title else None,
        )
    except RuntimeError as e:
        raise HTTPException(400, str(e)) from None
    return res


def _clip_file(cid, field):
    c = db.one(f"SELECT {field} FROM clips WHERE id=?", (cid,))
    if not c or not c[field] or not Path(c[field]).exists():
        raise HTTPException(404, "file tidak ada")
    return c[field]


@router.get("/clips/{cid}/video")
def clip_video(cid: str):
    return FileResponse(_clip_file(cid, "output_path"), media_type="video/mp4")


@router.get("/clips/{cid}/thumb")
def clip_thumb(cid: str):
    return FileResponse(_clip_file(cid, "thumb_path"), media_type="image/jpeg")
