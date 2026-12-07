"""FastAPI Router untuk AryoClip Voice Studio (Voice Cloning, Video Analysis, Script, Sync & Export)."""
from __future__ import annotations

import json
import shutil
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Literal

from fastapi import APIRouter, HTTPException, Request
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

import config
import db
import styles
from voice_studio import analyzer, mixer, profiles, script_gen, sync, tts_providers

router = APIRouter(tags=["Voice Studio"])

_EXECUTOR = ThreadPoolExecutor(max_workers=2, thread_name_prefix="aryoclip-vs")
_CANCEL_LOCK = threading.Lock()
_CANCEL_EVENTS: dict[str, threading.Event] = {}


def _studio_dir() -> Path:
    d = config.DATA / "voice_studio"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _project_dir(project_id: str) -> Path:
    d = _studio_dir() / project_id
    d.mkdir(parents=True, exist_ok=True)
    return d


def _set_project_progress(project_id: str, status: str, pct: float, detail: str = "", error: str = "") -> None:
    db.exec_(
        "UPDATE voiceover_projects SET status=?, progress_pct=?, progress_detail=?, error=?, updated_at=? WHERE id=?",
        (status, round(float(pct), 1), detail[:300], error[:500], db.now(), project_id),
    )


def _get_cancel_event(project_id: str) -> threading.Event:
    with _CANCEL_LOCK:
        ev = _CANCEL_EVENTS.get(project_id)
        if ev is None:
            ev = threading.Event()
            _CANCEL_EVENTS[project_id] = ev
        return ev


def _reset_cancel_event(project_id: str) -> threading.Event:
    with _CANCEL_LOCK:
        ev = threading.Event()
        _CANCEL_EVENTS[project_id] = ev
        return ev


class _ProjectCancelled(Exception):
    pass


def _check_cancelled(project_id: str) -> None:
    if _get_cancel_event(project_id).is_set():
        raise _ProjectCancelled("Proses dibatalkan oleh pengguna")


def _hydrate_project(row: dict[str, Any] | None) -> dict[str, Any]:
    if not row:
        raise HTTPException(404, "Project Voice Studio tidak ditemukan")
    try:
        row["analysis_data"] = json.loads(row.get("analysis_data") or "{}")
    except json.JSONDecodeError:
        row["analysis_data"] = {}
    row["mute_original"] = bool(row.get("mute_original"))
    return row


def _get_project_full(project_id: str) -> dict[str, Any]:
    proj = _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    script = db.one(
        "SELECT * FROM voiceover_scripts WHERE project_id=? ORDER BY version DESC LIMIT 1",
        (project_id,),
    )
    segments = (
        db.all_(
            "SELECT * FROM voiceover_segments WHERE project_id=? AND script_id=? ORDER BY segment_index ASC",
            (project_id, script["id"]),
        )
        if script
        else []
    )
    for seg in segments:
        ap = seg.get("audio_path") or ""
        if ap and Path(ap).is_file():
            seg["audio_url"] = f"/voice-studio/media/seg/{project_id}/{Path(ap).name}"
        else:
            seg["audio_url"] = ""
    exports = db.all_(
        "SELECT * FROM voiceover_exports WHERE project_id=? ORDER BY created_at DESC LIMIT 10",
        (project_id,),
    )
    for ex in exports:
        op = ex.get("output_path") or ""
        sp = ex.get("srt_path") or ""
        ex["video_url"] = f"/voice-studio/media/export/{project_id}/{Path(op).name}" if op and Path(op).is_file() else ""
        ex["srt_url"] = f"/voice-studio/media/export/{project_id}/{Path(sp).name}" if sp and Path(sp).is_file() else ""
    profile = None
    if proj.get("voice_profile_id"):
        try:
            profile = profiles.get_profile(proj["voice_profile_id"])
        except KeyError:
            profile = None
    return {
        "project": proj,
        "profile": profile,
        "script": script,
        "segments": segments,
        "exports": exports,
    }


# ---------------------------------------------------------------------------
# Providers & Presets
# ---------------------------------------------------------------------------

@router.get("/voice-studio/providers")
def get_providers():
    return {"providers": tts_providers.list_provider_capabilities()}


@router.get("/voice-studio/presets")
def get_presets():
    return {"presets": script_gen.list_presets()}


# ---------------------------------------------------------------------------
# Voice Profiles Management
# ---------------------------------------------------------------------------

@router.get("/voice-studio/profiles")
def list_voice_profiles():
    return {"profiles": profiles.list_profiles()}


@router.post("/voice-studio/profiles/upload-sample")
async def upload_voice_sample(request: Request, filename: str = "sample.wav", provider: str = "edge-tts"):
    raw = await request.body()
    if len(raw) > 50 * 1024 * 1024:
        raise HTTPException(413, "Ukuran sampel suara maksimal 50 MB")
    try:
        saved = profiles.save_uploaded_sample(raw, filename)
        report = profiles.validate_voice_sample(saved, provider=provider)
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal memproses sampel suara: {exc}") from None
    return {"sample_path": str(saved), "quality_report": report}


class ValidateSampleIn(BaseModel):
    file_path: str
    provider: str = "edge-tts"


@router.post("/voice-studio/profiles/validate")
def validate_sample_path(body: ValidateSampleIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    src = Path(_check_local_file(body.file_path))
    try:
        report = profiles.validate_voice_sample(src, provider=body.provider)
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    return {"sample_path": str(src), "quality_report": report}


class ProfileCreateIn(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)
    sample_path: str
    provider: Literal["elevenlabs", "rvc", "edge-tts", "sapi"] = "edge-tts"
    language: Literal["id", "en"] = "id"
    consent_confirmed: bool = False
    provider_voice_id: str = ""


@router.post("/voice-studio/profiles")
def create_voice_profile(body: ProfileCreateIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    src = _check_local_file(body.sample_path)
    try:
        prof = profiles.create_profile(
            name=body.name,
            sample_path=src,
            provider=body.provider,
            language=body.language,
            consent_confirmed=body.consent_confirmed,
            provider_voice_id=body.provider_voice_id,
        )
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal membuat profil suara: {exc}") from None
    return {"profile": prof}


class ProfileRenameIn(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)


@router.patch("/voice-studio/profiles/{profile_id}")
def rename_voice_profile(profile_id: str, body: ProfileRenameIn):
    try:
        prof = profiles.rename_profile(profile_id, body.name)
    except KeyError:
        raise HTTPException(404, "Profil suara tidak ditemukan") from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    return {"profile": prof}


@router.delete("/voice-studio/profiles/{profile_id}")
def delete_voice_profile(profile_id: str, delete_file: bool = True):
    try:
        res = profiles.delete_profile(profile_id, delete_sample_file=delete_file)
    except KeyError:
        raise HTTPException(404, "Profil suara tidak ditemukan") from None
    return res


@router.get("/voice-studio/profiles/{profile_id}/sample")
def stream_profile_sample(profile_id: str):
    try:
        prof = profiles.get_profile(profile_id)
    except KeyError:
        raise HTTPException(404, "Profil suara tidak ditemukan") from None
    src = Path(prof.get("sample_path") or "")
    if not src.is_file():
        raise HTTPException(404, "File sampel suara tidak ditemukan")
    media = {".wav": "audio/wav", ".mp3": "audio/mpeg", ".m4a": "audio/mp4"}.get(src.suffix.lower(), "audio/mpeg")
    return FileResponse(src, media_type=media)


class ProfileTestIn(BaseModel):
    text: str = ""
    language: Literal["id", "en"] | None = None


@router.post("/voice-studio/profiles/{profile_id}/test")
def test_voice_profile(profile_id: str, body: ProfileTestIn):
    try:
        prof = profiles.get_profile(profile_id)
    except KeyError:
        raise HTTPException(404, "Profil suara tidak ditemukan") from None

    lang = body.language or prof.get("language") or "id"
    sample_text = (body.text or "").strip() or (
        f"Halo, ini adalah uji suara untuk profil {prof['name']} di AryoClip Voice Studio."
        if lang == "id"
        else f"Hello, this is a voice test for profile {prof['name']} in AryoClip Voice Studio."
    )
    sample_text = " ".join(sample_text.split()[:30])

    test_dir = _studio_dir() / "tests"
    test_dir.mkdir(parents=True, exist_ok=True)
    prov = tts_providers.get_voice_provider(prof.get("provider"))
    try:
        audio = prov.synthesize(sample_text, test_dir, language=lang, profile=prof)
    except PermissionError as exc:
        raise HTTPException(403, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal menguji suara: {exc}") from None

    return {
        "audio_url": f"/voice-studio/media/test/global/{audio.name}",
        "provider": prov.capabilities.provider_id,
        "cloning_active": prov.capabilities.supports_cloning,
    }


# ---------------------------------------------------------------------------
# Voiceover Projects, Analysis, Script, Synthesis & Export
# ---------------------------------------------------------------------------

@router.get("/voice-studio/projects")
def list_projects():
    rows = db.all_("SELECT * FROM voiceover_projects ORDER BY updated_at DESC LIMIT 30")
    return {"projects": [_hydrate_project(r) for r in rows]}


class ProjectCreateIn(BaseModel):
    video_path: str
    project_name: str = ""
    voice_profile_id: str | None = None
    narration_style: str = "Casual"
    language: Literal["id", "en"] = "id"
    mode: Literal["auto", "assisted"] = "assisted"
    bgm_path: str = ""
    bgm_volume: float = 0.18
    mute_original: bool = True


@router.post("/voice-studio/projects")
def create_project(body: ProjectCreateIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    vpath = Path(_check_local_file(body.video_path))
    pid = db.new_id()[:12]
    ts = db.now()
    name = (body.project_name or "").strip() or vpath.stem[:60] or "Voiceover Project"
    vp_id = (body.voice_profile_id or "").strip() or None
    if vp_id:
        try:
            profiles.get_profile(vp_id)
        except KeyError:
            vp_id = None

    db.exec_(
        """INSERT INTO voiceover_projects
           (id, video_id, video_path, voice_profile_id, project_name, narration_style,
            language, mode, status, progress_pct, progress_detail, analysis_data,
            bgm_path, bgm_volume, mute_original, error, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (
            pid,
            "",
            str(vpath),
            vp_id,
            name,
            body.narration_style or "Casual",
            body.language,
            body.mode,
            "draft",
            0,
            "Project siap",
            "{}",
            (body.bgm_path or "").strip(),
            max(0.02, min(0.6, float(body.bgm_volume))),
            1 if body.mute_original else 0,
            "",
            ts,
            ts,
        ),
    )
    return _get_project_full(pid)


@router.get("/voice-studio/projects/{project_id}")
def get_project(project_id: str):
    return _get_project_full(project_id)


class ProjectPatchIn(BaseModel):
    project_name: str | None = None
    voice_profile_id: str | None = None
    narration_style: str | None = None
    language: Literal["id", "en"] | None = None
    bgm_path: str | None = None
    bgm_volume: float | None = None
    mute_original: bool | None = None


@router.patch("/voice-studio/projects/{project_id}")
def update_project(project_id: str, body: ProjectPatchIn):
    proj = _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    upd: dict[str, Any] = {"updated_at": db.now()}
    if body.project_name is not None:
        upd["project_name"] = body.project_name.strip()[:80] or proj["project_name"]
    if body.voice_profile_id is not None:
        upd["voice_profile_id"] = body.voice_profile_id.strip() or None
    if body.narration_style is not None:
        upd["narration_style"] = body.narration_style
    if body.language is not None:
        upd["language"] = body.language
    if body.bgm_path is not None:
        upd["bgm_path"] = body.bgm_path.strip()
    if body.bgm_volume is not None:
        upd["bgm_volume"] = max(0.02, min(0.6, float(body.bgm_volume)))
    if body.mute_original is not None:
        upd["mute_original"] = 1 if body.mute_original else 0
    db.update("voiceover_projects", project_id, upd)
    return _get_project_full(project_id)


def _run_analyze_sync(project_id: str, topic_hint: str = "", force: bool = False) -> dict[str, Any]:
    proj = _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    existing = proj.get("analysis_data") or {}
    if not force and existing.get("scenes"):
        _set_project_progress(project_id, "analyzed", 100, "Menggunakan cache analisis video")
        return existing

    def _on_prog(pct: float, detail: str) -> None:
        _check_cancelled(project_id)
        _set_project_progress(project_id, "analyzing", pct, detail)

    res = analyzer.analyze_video(
        Path(proj["video_path"]),
        language=proj.get("language") or "id",
        topic_hint=topic_hint,
        on_progress=_on_prog,
    )
    db.exec_(
        "UPDATE voiceover_projects SET analysis_data=?, status='analyzed', progress_pct=100, progress_detail=?, error='', updated_at=? WHERE id=?",
        (json.dumps(res), res.get("note") or "Analisis selesai", db.now(), project_id),
    )
    return res


class AnalyzeIn(BaseModel):
    topic_hint: str = ""
    force: bool = False


@router.post("/voice-studio/projects/{project_id}/analyze")
def start_analyze_project(project_id: str, body: AnalyzeIn):
    _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    _reset_cancel_event(project_id)
    _set_project_progress(project_id, "analyzing", 5, "Menyiapkan analisis video…")

    def _job():
        try:
            _run_analyze_sync(project_id, topic_hint=body.topic_hint, force=body.force)
        except _ProjectCancelled:
            _set_project_progress(project_id, "cancelled", 0, "Dibatalkan oleh pengguna")
        except Exception as exc:  # noqa: BLE001
            _set_project_progress(project_id, "error", 0, "Analisis gagal", str(exc))

    _EXECUTOR.submit(_job)
    return {"started": True, "project_id": project_id, "status": "analyzing"}


class ScriptGenIn(BaseModel):
    niche: str = ""
    custom_instruction: str = ""


def _generate_and_save_script(project_id: str, niche: str = "", custom_instruction: str = "") -> dict[str, Any]:
    proj = _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    adata = proj.get("analysis_data") or {}
    if not adata.get("scenes"):
        raise ValueError("Jalankan analisis video terlebih dahulu sebelum membuat naskah")

    prof_name = ""
    if proj.get("voice_profile_id"):
        try:
            prof_name = profiles.get_profile(proj["voice_profile_id"])["name"]
        except KeyError:
            pass

    gen = script_gen.generate_segmented_script(
        adata,
        title=proj.get("project_name") or "",
        niche=niche,
        language=proj.get("language") or "id",
        style_name=proj.get("narration_style") or "Casual",
        custom_instruction=custom_instruction,
        voice_profile_name=prof_name,
    )

    last_ver = db.one("SELECT MAX(version) AS v FROM voiceover_scripts WHERE project_id=?", (project_id,))
    next_ver = int((last_ver or {}).get("v") or 0) + 1
    script_id = db.new_id()[:12]
    ts = db.now()

    db.exec_(
        "INSERT INTO voiceover_scripts (id, project_id, version, full_script, created_at) VALUES (?,?,?,?,?)",
        (script_id, project_id, next_ver, gen["full_script"], ts),
    )
    for seg in gen["segments"]:
        seg_id = db.new_id()[:12]
        db.exec_(
            """INSERT INTO voiceover_segments
               (id, project_id, script_id, segment_index, start_time, end_time,
                scene_description, narration_text, emotion, speaking_instruction,
                audio_path, audio_duration, effective_speed, sync_status, generation_status, error, created_at)
               VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
            (
                seg_id,
                project_id,
                script_id,
                seg["segment_index"],
                seg["start_time"],
                seg["end_time"],
                seg["scene_description"],
                seg["narration_text"],
                seg["emotion"],
                seg["speaking_instruction"],
                "",
                0,
                1.0,
                "pending",
                "pending",
                "",
                ts,
            ),
        )
    _set_project_progress(project_id, "scripted", 100, gen.get("note") or "Naskah dibuat")
    return _get_project_full(project_id)


@router.post("/voice-studio/projects/{project_id}/script")
def generate_project_script(project_id: str, body: ScriptGenIn):
    try:
        return _generate_and_save_script(project_id, niche=body.niche, custom_instruction=body.custom_instruction)
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal membuat naskah: {exc}") from None


class SegmentPatchIn(BaseModel):
    narration_text: str | None = None
    emotion: str | None = None
    start_time: float | None = None
    end_time: float | None = None


@router.patch("/voice-studio/segments/{segment_id}")
def update_segment(segment_id: str, body: SegmentPatchIn):
    seg = db.one("SELECT * FROM voiceover_segments WHERE id=?", (segment_id,))
    if not seg:
        raise HTTPException(404, "Segmen tidak ditemukan")
    upd: dict[str, Any] = {}
    if body.narration_text is not None:
        upd["narration_text"] = body.narration_text.strip()
        upd["generation_status"] = "stale"
        upd["sync_status"] = "pending"
    if body.emotion is not None:
        upd["emotion"] = body.emotion.strip() or "neutral"
    if body.start_time is not None:
        upd["start_time"] = max(0.0, float(body.start_time))
    if body.end_time is not None:
        upd["end_time"] = max(float(upd.get("start_time", seg["start_time"])) + 0.5, float(body.end_time))
    if upd:
        db.update("voiceover_segments", segment_id, upd)
    return {"segment": db.one("SELECT * FROM voiceover_segments WHERE id=?", (segment_id,))}


def _synthesize_single_segment(project_id: str, segment_id: str, allow_condense: bool = True) -> dict[str, Any]:
    proj = _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    seg = db.one("SELECT * FROM voiceover_segments WHERE id=? AND project_id=?", (segment_id, project_id))
    if not seg:
        raise KeyError("Segmen tidak ditemukan")

    prof = None
    provider_id = "edge-tts"
    if proj.get("voice_profile_id"):
        try:
            prof = profiles.get_profile(proj["voice_profile_id"])
            provider_id = prof.get("provider") or "edge-tts"
        except KeyError:
            prof = None

    preset = script_gen.get_preset(proj.get("narration_style") or "Casual")
    seg_dir = _project_dir(project_id) / "segments"
    seg_dir.mkdir(parents=True, exist_ok=True)

    res = sync.synthesize_and_sync_segment(
        seg,
        seg_dir,
        provider_id=provider_id,
        profile=prof,
        language=proj.get("language") or "id",
        base_speed=float(preset["speaking_speed"]),
        allow_condense=allow_condense,
    )
    db.update(
        "voiceover_segments",
        segment_id,
        {
            "audio_path": res["audio_path"],
            "audio_duration": res["audio_duration"],
            "effective_speed": res["effective_speed"],
            "sync_status": res["sync_status"],
            "narration_text": res["narration_text"],
            "generation_status": "done",
            "error": "",
        },
    )
    updated = db.one("SELECT * FROM voiceover_segments WHERE id=?", (segment_id,)) or {}
    ap = updated.get("audio_path") or ""
    updated["audio_url"] = f"/voice-studio/media/seg/{project_id}/{Path(ap).name}" if ap else ""
    return {
        "segment": updated,
        "cloning_active": res["cloning_active"],
        "provider_label": res["provider_label"],
    }


@router.post("/voice-studio/segments/{segment_id}/regenerate")
def regenerate_segment(segment_id: str):
    seg = db.one("SELECT * FROM voiceover_segments WHERE id=?", (segment_id,))
    if not seg:
        raise HTTPException(404, "Segmen tidak ditemukan")
    try:
        return _synthesize_single_segment(seg["project_id"], segment_id, allow_condense=False)
    except PermissionError as exc:
        raise HTTPException(403, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        db.update("voiceover_segments", segment_id, {"generation_status": "error", "error": str(exc)[:300]})
        raise HTTPException(500, f"Gagal generate ulang segmen: {exc}") from None


def _run_synthesize_all_sync(project_id: str, only_pending: bool = False) -> None:
    full = _get_project_full(project_id)
    segs = full["segments"]
    if not segs:
        raise ValueError("Belum ada segmen naskah untuk di-generate")

    targets = [
        s for s in segs
        if not only_pending or s.get("generation_status") != "done" or not s.get("audio_path") or not Path(s["audio_path"]).is_file()
    ]
    total = max(1, len(targets))
    for idx, seg in enumerate(targets, 1):
        _check_cancelled(project_id)
        _set_project_progress(
            project_id,
            "synthesizing",
            round((idx - 1) * 100 / total, 1),
            f"Menghasilkan suara segmen {idx} dari {total}…",
        )
        _synthesize_single_segment(project_id, seg["id"], allow_condense=True)
    _set_project_progress(project_id, "voiced", 100, "Seluruh segmen suara selesai & tersinkronisasi")


@router.post("/voice-studio/projects/{project_id}/synthesize")
def start_synthesize_project(project_id: str, only_pending: bool = True):
    _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    _reset_cancel_event(project_id)
    _set_project_progress(project_id, "synthesizing", 2, "Memulai sintesis suara…")

    def _job():
        try:
            _run_synthesize_all_sync(project_id, only_pending=only_pending)
        except Exception as exc:  # noqa: BLE001
            _set_project_progress(project_id, "error", 0, "Sintesis suara gagal", str(exc))

    _EXECUTOR.submit(_job)
    return {"started": True, "project_id": project_id, "status": "synthesizing"}


@router.post("/voice-studio/projects/{project_id}/preview-audio")
def preview_mixed_audio(project_id: str):
    full = _get_project_full(project_id)
    proj = full["project"]
    segs = full["segments"]
    if not segs:
        raise HTTPException(400, "Belum ada segmen narasi")

    meta = (proj.get("analysis_data") or {}).get("metadata") or {}
    dur = float(meta.get("duration_s") or analyzer.probe_video_metadata(Path(proj["video_path"]))["duration_s"])
    preset = script_gen.get_preset(proj.get("narration_style") or "Casual")
    out_wav = _project_dir(project_id) / f"preview_mix_{db.new_id()[:6]}.wav"
    try:
        mixer.build_voiceover_mix(
            segs,
            out_wav,
            video_path=Path(proj["video_path"]),
            total_duration_s=dur,
            bgm_path=proj.get("bgm_path") or "",
            bgm_volume=float(proj.get("bgm_volume") or 0.18),
            mute_original=bool(proj.get("mute_original")),
            pause_s=float(preset["pause_s"]),
        )
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal membuat preview audio: {exc}") from None

    return {"audio_url": f"/voice-studio/media/export/{project_id}/{out_wav.name}"}


class ExportIn(BaseModel):
    aspect: Literal["9:16", "16:9"] = "16:9"
    style_id: str | None = None


def _run_export_sync(project_id: str, aspect: str = "16:9", style_id: str | None = None) -> dict[str, Any]:
    _check_cancelled(project_id)
    full = _get_project_full(project_id)
    proj = full["project"]
    segs = full["segments"]
    if not segs:
        raise ValueError("Belum ada segmen narasi")

    _set_project_progress(project_id, "mixing", 25, "Melakukan mixing & normalisasi audio…")
    meta = (proj.get("analysis_data") or {}).get("metadata") or {}
    dur = float(meta.get("duration_s") or analyzer.probe_video_metadata(Path(proj["video_path"]))["duration_s"])
    preset = script_gen.get_preset(proj.get("narration_style") or "Casual")

    pdir = _project_dir(project_id)
    eid = db.new_id()[:8]
    mix_wav = pdir / f"mix_{eid}.wav"
    _, placed = mixer.build_voiceover_mix(
        segs,
        mix_wav,
        video_path=Path(proj["video_path"]),
        total_duration_s=dur,
        bgm_path=proj.get("bgm_path") or "",
        bgm_volume=float(proj.get("bgm_volume") or 0.18),
        mute_original=bool(proj.get("mute_original")),
        pause_s=float(preset["pause_s"]),
    )

    _check_cancelled(project_id)
    _set_project_progress(project_id, "mixing", 65, "Merender video final & subtitle…")

    st_cfg = db.get_settings()
    st_id = style_id or st_cfg.get("caption_style_id") or styles.DEFAULT_ID
    style = styles.get(st_id) or styles.get(styles.DEFAULT_ID)

    out_mp4 = pdir / f"voiceover_{eid}.mp4"
    out_srt = pdir / f"voiceover_{eid}.srt"
    with tempfile.TemporaryDirectory(prefix="aryoclip-vsexp-") as td:
        mixer.export_voiceover_video(
            Path(proj["video_path"]),
            mix_wav,
            placed,
            out_mp4,
            out_srt,
            Path(td),
            style=style,
            aspect=aspect,
        )

    final_dur = sync.probe_audio_duration(out_mp4)
    exp_id = db.new_id()[:12]
    db.exec_(
        """INSERT INTO voiceover_exports
           (id, project_id, output_path, srt_path, output_format, duration, status, error, created_at)
           VALUES (?,?,?,?,?,?,?,?,?)""",
        (exp_id, project_id, str(out_mp4), str(out_srt), "mp4", round(final_dur, 2), "done", "", db.now()),
    )
    _set_project_progress(project_id, "done", 100, "Export video selesai!")
    return {
        "id": exp_id,
        "video_url": f"/voice-studio/media/export/{project_id}/{out_mp4.name}",
        "srt_url": f"/voice-studio/media/export/{project_id}/{out_srt.name}",
        "output_path": str(out_mp4),
    }


@router.post("/voice-studio/projects/{project_id}/export")
def start_export_project(project_id: str, body: ExportIn):
    _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    _reset_cancel_event(project_id)
    _set_project_progress(project_id, "mixing", 10, "Menyiapkan export video…")

    def _job():
        try:
            _run_export_sync(project_id, aspect=body.aspect, style_id=body.style_id)
        except _ProjectCancelled:
            _set_project_progress(project_id, "cancelled", 0, "Dibatalkan oleh pengguna")
        except Exception as exc:  # noqa: BLE001
            _set_project_progress(project_id, "error", 0, "Export gagal", str(exc))

    _EXECUTOR.submit(_job)
    return {"started": True, "project_id": project_id, "status": "mixing"}


class RunAutoIn(BaseModel):
    topic_hint: str = ""
    niche: str = ""
    aspect: Literal["9:16", "16:9"] = "16:9"
    style_id: str | None = None


@router.post("/voice-studio/projects/{project_id}/run-auto")
def run_full_automatic(project_id: str, body: RunAutoIn):
    _hydrate_project(db.one("SELECT * FROM voiceover_projects WHERE id=?", (project_id,)))
    _reset_cancel_event(project_id)
    _set_project_progress(project_id, "analyzing", 5, "Mode Full Auto dimulai…")

    def _job():
        try:
            _run_analyze_sync(project_id, topic_hint=body.topic_hint, force=False)
            _check_cancelled(project_id)
            _set_project_progress(project_id, "scripting", 35, "Membuat naskah AI per scene…")
            _generate_and_save_script(project_id, niche=body.niche)
            _check_cancelled(project_id)
            _run_synthesize_all_sync(project_id, only_pending=False)
            _check_cancelled(project_id)
            _run_export_sync(project_id, aspect=body.aspect, style_id=body.style_id)
        except _ProjectCancelled:
            _set_project_progress(project_id, "cancelled", 0, "Dibatalkan oleh pengguna")
        except Exception as exc:  # noqa: BLE001
            _set_project_progress(project_id, "error", 0, "Full Auto gagal", str(exc))

    _EXECUTOR.submit(_job)
    return {"started": True, "project_id": project_id, "status": "analyzing"}


@router.post("/voice-studio/projects/{project_id}/cancel")
def cancel_project_task(project_id: str):
    _get_cancel_event(project_id).set()
    _set_project_progress(project_id, "cancelled", 0, "Dibatalkan oleh pengguna")
    return {"cancelled": True, "project_id": project_id}


@router.get("/voice-studio/media/{kind}/{project_id}/{fname}")
def serve_voice_studio_media(kind: Literal["seg", "export", "test"], project_id: str, fname: str):
    safe_name = Path(fname).name
    if kind == "test":
        base = (_studio_dir() / "tests").resolve()
    elif kind == "seg":
        base = (_project_dir(project_id) / "segments").resolve()
    else:
        base = _project_dir(project_id).resolve()
    target = (base / safe_name).resolve()
    if target.parent != base or not target.is_file():
        raise HTTPException(404, "Media Voice Studio tidak ditemukan")
    media = {
        ".mp3": "audio/mpeg",
        ".wav": "audio/wav",
        ".m4a": "audio/mp4",
        ".mp4": "video/mp4",
        ".srt": "text/plain; charset=utf-8",
    }.get(target.suffix.lower(), "application/octet-stream")
    return FileResponse(target, media_type=media)
