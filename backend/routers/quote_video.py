"""FastAPI Router untuk AI Quote Video Generator (/api/quote-video/v1)."""
from __future__ import annotations

import json
import tempfile
from pathlib import Path
from typing import Any, Literal

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

import config
import db
import keys
from quote_video import assets, generator, niches, renderer, templates, voice_clone

router = APIRouter(prefix="/api/quote-video/v1", tags=["AI Quote Video"])

_llm = generator.AryoQuoteLLMProvider()
_tts = generator.AryoQuoteTTSProvider()
_assets = assets.LocalVisualAssetManager()
_render = renderer.SQLiteQuoteRenderProvider()


def _preview_dir() -> Path:
    d = config.DATA / "quote_previews"
    d.mkdir(parents=True, exist_ok=True)
    return d


# ---------- Niches ----------

class NicheIn(BaseModel):
    name: str = Field(..., min_length=2, max_length=60)
    slug: str | None = None
    description: str = ""
    language: str = "id"
    tone: str = "inspirational"
    writing_instructions: str = ""
    default_template_id: str | None = "tpl-dark-aesthetic"
    default_visual_style: str = "dark_minimal"
    is_active: bool = True


@router.get("/niches")
def get_niches(include_inactive: int = 0):
    return {"niches": niches.list_niches(include_inactive=bool(include_inactive))}


@router.post("/niches")
def post_niche(body: NicheIn):
    try:
        return {"niche": niches.create_niche(body.model_dump())}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.put("/niches/{nid}")
def put_niche(nid: str, body: dict[str, Any]):
    try:
        return {"niche": niches.update_niche(nid, body)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.delete("/niches/{nid}")
def del_niche(nid: str):
    try:
        niches.delete_niche(nid)
        return {"ok": True, "id": nid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


# ---------- Templates ----------

@router.get("/templates")
def get_templates():
    return {"templates": templates.list_templates()}


# ---------- Generators ----------

class QuoteGenIn(BaseModel):
    project_id: str | None = None
    niche_id: str = "niche-motivasi"
    topic: str = ""
    language: Literal["id", "en"] = "id"
    tone: str = "inspirational"
    count: int = Field(default=3, ge=1, le=5)
    target_audience: str = "umum"


@router.post("/generate/quote")
def generate_quote_route(body: QuoteGenIn):
    n = niches.get_niche(body.niche_id) or {}
    vars_list = _llm.generate_quote({
        "niche_name": n.get("name") or "Motivasi",
        "writing_instructions": n.get("writing_instructions") or "",
        "topic": body.topic,
        "language": body.language,
        "tone": body.tone or n.get("tone") or "inspirational",
        "count": body.count,
        "target_audience": body.target_audience,
    })
    if body.project_id and db.one("SELECT id FROM quote_projects WHERE id=?", (body.project_id,)):
        now = db.now()
        conn = db.conn()
        conn.execute("DELETE FROM quote_variations WHERE project_id=?", (body.project_id,))
        for idx, v in enumerate(vars_list):
            conn.execute(
                """INSERT INTO quote_variations (id, project_id, quote_text, hook, supporting_message,
                                                 closing_statement, suggested_title, is_selected, created_at)
                   VALUES (?,?,?,?,?,?,?,?,?)""",
                (
                    db.new_id(), body.project_id, v["quote"], v["hook"], v["supporting_message"],
                    v["closing_statement"], v["suggested_title"], 1 if idx == 0 else 0, now,
                ),
            )
        conn.commit()
    return {"variations": vars_list}


class ScriptGenIn(BaseModel):
    quote: str
    topic: str = ""
    duration_s: Literal[15, 30, 45, 60] = 30
    language: Literal["id", "en"] = "id"
    tone: str = "inspirational"


@router.post("/generate/script")
def generate_script_route(body: ScriptGenIn):
    script = _llm.generate_script(body.model_dump())
    return {"script": script}


class StoryboardGenIn(BaseModel):
    project_id: str | None = None
    niche_id: str = "niche-motivasi"
    quote: str
    script: str = ""
    duration_s: Literal[15, 30, 45, 60] = 30
    language: Literal["id", "en"] = "id"
    num_scenes: int = Field(default=3, ge=2, le=6)


@router.post("/generate/storyboard")
def generate_storyboard_route(body: StoryboardGenIn):
    n = niches.get_niche(body.niche_id) or {}
    scenes = _llm.generate_storyboard({
        "niche_name": n.get("name") or "Motivasi",
        "quote": body.quote,
        "script": body.script,
        "duration_s": body.duration_s,
        "language": body.language,
        "num_scenes": body.num_scenes,
    })
    if body.project_id and db.one("SELECT id FROM quote_projects WHERE id=?", (body.project_id,)):
        _save_project_scenes(body.project_id, scenes)
    return {"scenes": scenes, "total_duration_s": round(sum(s["duration"] for s in scenes), 2)}


def _save_project_scenes(project_id: str, scenes: list[dict[str, Any]]) -> None:
    now = db.now()
    conn = db.conn()
    conn.execute("DELETE FROM quote_scenes WHERE project_id=?", (project_id,))
    for idx, sc in enumerate(scenes, 1):
        conn.execute(
            """INSERT INTO quote_scenes (id, project_id, scene_number, duration_s, hook, quote_text,
                                         narration, subtitle, suggested_visual, text_animation, transition, created_at)
               VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
            (
                db.new_id(), project_id, int(sc.get("scene_number") or idx),
                float(sc.get("duration") or sc.get("duration_s") or 5.0),
                sc.get("hook") or "", sc.get("quote_text") or "",
                sc.get("narration") or "", sc.get("subtitle") or "",
                sc.get("suggested_visual") or "", sc.get("text_animation") or "pop",
                sc.get("transition") or "crossfade", now,
            ),
        )
    conn.commit()


# ---------- Visual & Audio Assets ----------

class AssetRegisterIn(BaseModel):
    file_path: str
    name: str | None = None
    source_type: Literal["upload", "ai_generated", "stock", "builtin"] = "upload"
    provider: str = "local"
    license_status: Literal["verified", "unverified", "cc_by"] = "unverified"
    attribution: str = ""


@router.get("/assets")
def list_assets_route(media_type: str | None = None):
    return {"assets": _assets.list_assets(media_type)}


@router.post("/assets/upload")
def upload_asset_route(body: AssetRegisterIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    src = Path(_check_local_file(body.file_path))
    try:
        asset = _assets.register_local_file(
            src,
            name=body.name,
            source_type=body.source_type,
            provider=body.provider,
            license_status=body.license_status,
            attribution=body.attribution,
        )
        return {"asset": asset}
    except (FileNotFoundError, ValueError) as exc:
        raise HTTPException(400, str(exc)) from None


class GenerateVisualIn(BaseModel):
    niche_id: str = "niche-motivasi"
    media_type: Literal["image", "video"] = "image"
    topic: str = ""
    resolution: Literal["1080x1920", "720x1280", "1080x1080", "1920x1080"] = "1080x1920"
    duration_s: int = Field(default=8, ge=4, le=30)
    use_ai: bool = True


@router.post("/assets/generate-visual")
def generate_visual_route(body: GenerateVisualIn):
    n = niches.get_niche(body.niche_id)
    try:
        asset = _assets.generate_niche_visual(
            n,
            media_type=body.media_type,
            topic=body.topic,
            resolution=body.resolution,
            duration_s=body.duration_s,
            use_ai=body.use_ai,
        )
        return {"asset": asset}
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal membuat visual niche: {exc}") from None


@router.delete("/assets/{aid}")
def delete_asset_route(aid: str):
    try:
        _assets.delete_asset(aid)
        return {"ok": True, "id": aid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


# ---------- Voices ----------

class VoicePreviewIn(BaseModel):
    text: str = ""
    language: Literal["id", "en"] = "id"
    voice: str | None = None
    speed: float = Field(default=1.0, ge=0.7, le=1.5)


class VoiceUploadIn(BaseModel):
    file_path: str
    name: str | None = None


class CloningKeyIn(BaseModel):
    api_key: str = ""


class RvcConfigIn(BaseModel):
    server_url: str = ""
    model_path: str = ""
    index_path: str = ""
    pitch: int = 0
    base_voice: str = ""


@router.get("/voices/cloning-status")
def voice_cloning_status():
    return voice_clone.get_cloning_status()


@router.post("/voices/cloning-key")
def save_voice_cloning_key(body: CloningKeyIn):
    clean = (body.api_key or "").strip()
    if clean and not clean.startswith("sk_"):
        raise HTTPException(
            400,
            "Format API key ElevenLabs tidak valid. Pastikan Anda memasukkan Secret API Key yang diawali 'sk_', bukan API Key ID.",
        )
    keys.set_("elevenlabs", clean)
    return {"ok": True, **voice_clone.get_cloning_status()}


@router.post("/voices/cloning-rvc")
def save_voice_cloning_rvc(body: RvcConfigIn):
    try:
        st = voice_clone.save_rvc_config(
            server_url=body.server_url,
            model_path=body.model_path,
            index_path=body.index_path,
            pitch=body.pitch,
            base_voice=body.base_voice,
        )
        return {"ok": True, **st}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.get("/voices")
def list_voices_route():
    voices = list(_tts.list_voices())
    status = voice_clone.get_cloning_status()
    if status["rvc_configured"]:
        voices.append({
            "id": "rvc:local",
            "label": "Suara Sendiri Lokal (Edge-TTS + RVC)",
            "language": "id",
            "engine": "local_rvc",
        })
    for a in _assets.list_assets("audio"):
        meta = a.get("metadata") or {}
        if meta.get("role") == "voice_sample":
            voices.append({
                "id": f"clone:{a['id']}",
                "label": f"{a['name']} (AI Voice Clone · Baca Teks Baru)",
                "language": "id",
                "engine": status["active_engine"] or "elevenlabs_clone",
            })
            voices.append({
                "id": f"custom:{a['id']}",
                "label": f"{a['name']} (Rekaman Asli Langsung)",
                "language": "id",
                "engine": "custom_upload",
            })
    return {"voices": voices, **status}


@router.post("/voices/upload")
def upload_voice_sample_route(body: VoiceUploadIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    src = Path(_check_local_file(body.file_path))
    if src.suffix.lower() not in assets.ALLOWED_AUDIO_EXTS:
        raise HTTPException(400, "Format contoh suara harus MP3, WAV, atau M4A")
    try:
        asset = _assets.register_local_file(
            src,
            name=body.name or src.stem,
            source_type="upload",
            provider="voice_sample",
            license_status="verified",
            attribution="User uploaded voice sample",
            extra_metadata={"role": "voice_sample"},
        )
        return {
            "asset": asset,
            "cloning_configured": voice_clone.is_cloning_configured(),
            "clone_voice": {
                "id": f"clone:{asset['id']}",
                "label": f"{asset['name']} (AI Voice Clone · Baca Teks Baru)",
                "language": "id",
                "engine": "elevenlabs_clone",
            },
            "voice": {
                "id": f"custom:{asset['id']}",
                "label": f"{asset['name']} (Rekaman Asli Langsung)",
                "language": "id",
                "engine": "custom_upload",
            },
        }
    except (FileNotFoundError, ValueError) as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/voices/preview")
def preview_voice_route(body: VoicePreviewIn):
    sid = db.new_id()[:8]
    out_dir = _preview_dir()
    voice_id = (body.voice or "").strip()
    if voice_id.startswith(("clone:", "rvc:")):
        aid = "local" if voice_id.startswith("rvc:") else voice_id.split(":", 1)[1].strip()
        sample_txt = " ".join((body.text or "").split()[:30]) or (
            "Halo, ini contoh suara kloning AI untuk membaca naskah baru di AryoClip."
            if body.language == "id"
            else "Hello, this is your AI cloned voice reading new text in AryoClip."
        )
        try:
            with tempfile.TemporaryDirectory(prefix="aryoclip-qvp-") as td:
                raw = voice_clone.synthesize_cloned_tts(sample_txt, aid, Path(td), language=body.language)
                audio = _tts._apply_speed(raw, body.speed)
                target = out_dir / f"preview_{sid}{audio.suffix.lower()}"
                target.write_bytes(audio.read_bytes())
            return {"audio_url": f"/api/quote-video/v1/voices/preview/{target.name}"}
        except (FileNotFoundError, ValueError, RuntimeError) as exc:
            raise HTTPException(400, str(exc)) from None

    if voice_id.startswith("custom:"):
        aid = voice_id.split(":", 1)[1].strip()
        a = _assets.get_asset_metadata(aid)
        if not a or not Path(a["file_path"]).is_file():
            raise HTTPException(404, "Contoh suara tidak ditemukan")
        with tempfile.TemporaryDirectory(prefix="aryoclip-qvp-") as td:
            src = Path(a["file_path"])
            copied = Path(td) / f"sample{src.suffix.lower()}"
            copied.write_bytes(src.read_bytes())
            audio = _tts._apply_speed(copied, body.speed)
            target = out_dir / f"preview_{sid}{audio.suffix.lower()}"
            target.write_bytes(audio.read_bytes())
        return {"audio_url": f"/api/quote-video/v1/voices/preview/{target.name}"}

    with tempfile.TemporaryDirectory(prefix="aryoclip-qvp-") as td:
        audio = _tts.preview_voice(body.text, Path(td), language=body.language, voice=body.voice, speed=body.speed)
        target = out_dir / f"preview_{sid}{audio.suffix}"
        target.write_bytes(audio.read_bytes())
    return {"audio_url": f"/api/quote-video/v1/voices/preview/{target.name}"}


@router.get("/voices/preview/{fname}")
def get_voice_preview(fname: str):
    base = _preview_dir().resolve()
    target = (base / Path(fname).name).resolve()
    if target.parent != base or not target.is_file():
        raise HTTPException(404, "Audio preview tidak ditemukan")
    media = "audio/mpeg" if target.suffix.lower() == ".mp3" else "audio/wav"
    return FileResponse(target, media_type=media)


# ---------- Projects ----------

class ProjectIn(BaseModel):
    title: str = "Untitled Quote Video"
    niche_id: str | None = "niche-motivasi"
    topic: str = ""
    language: Literal["id", "en"] = "id"
    tone: str = "inspirational"
    target_audience: str = "umum"
    duration_s: Literal[15, 30, 45, 60] = 30
    resolution: Literal["1080x1920", "720x1280", "1080x1080", "1920x1080"] = "1080x1920"
    template_id: str | None = "tpl-dark-aesthetic"
    selected_quote: str = ""
    selected_hook: str = ""
    supporting_message: str = ""
    closing_statement: str = ""
    script_text: str = ""
    voice_config: dict[str, Any] = Field(default_factory=dict)
    subtitle_config: dict[str, Any] = Field(default_factory=dict)
    visual_config: dict[str, Any] = Field(default_factory=dict)
    scenes: list[dict[str, Any]] | None = None
    background_asset_id: str | None = None
    music_asset_id: str | None = None


def _hydrate_project(p: dict[str, Any]) -> dict[str, Any]:
    for col in ("voice_config", "subtitle_config", "visual_config"):
        try:
            p[col] = json.loads(p.get(col) or "{}")
        except json.JSONDecodeError:
            p[col] = {}
    p["scenes"] = db.all_("SELECT * FROM quote_scenes WHERE project_id=? ORDER BY scene_number ASC", (p["id"],))
    p["variations"] = db.all_("SELECT * FROM quote_variations WHERE project_id=?", (p["id"],))
    p["assets"] = db.all_(
        """SELECT pa.role, ma.* FROM project_assets pa
           JOIN media_assets ma ON ma.id = pa.asset_id WHERE pa.project_id=?""",
        (p["id"],),
    )
    p["outputs"] = db.all_("SELECT * FROM render_outputs WHERE project_id=? ORDER BY created_at DESC", (p["id"],))
    p["latest_job"] = db.one("SELECT * FROM render_jobs WHERE project_id=? ORDER BY created_at DESC LIMIT 1", (p["id"],))
    return p


@router.get("/projects")
def list_projects():
    niches.seed_niches()
    templates.seed_templates()
    rows = db.all_(
        """SELECT p.*, n.name AS niche_name, t.name AS template_name,
                  (SELECT COUNT(*) FROM render_outputs o WHERE o.project_id = p.id) AS output_count
           FROM quote_projects p
           LEFT JOIN niches n ON n.id = p.niche_id
           LEFT JOIN video_templates t ON t.id = p.template_id
           ORDER BY p.updated_at DESC"""
    )
    return {"projects": rows}


@router.post("/projects")
def create_project(body: ProjectIn):
    niches.seed_niches()
    templates.seed_templates()
    pid = db.new_id()
    now = db.now()
    niche_id = body.niche_id if (body.niche_id and niches.get_niche(body.niche_id)) else None
    tpl_id = body.template_id if (body.template_id and templates.get_template(body.template_id)) else "tpl-dark-aesthetic"

    db.exec_(
        """INSERT INTO quote_projects (id, title, niche_id, topic, language, tone, target_audience,
                                       duration_s, resolution, template_id, selected_quote, selected_hook,
                                       supporting_message, closing_statement, script_text,
                                       voice_config, subtitle_config, visual_config, status, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, 'draft', ?, ?)""",
        (
            pid, body.title.strip() or "Untitled Quote Video", niche_id, body.topic,
            body.language, body.tone, body.target_audience, body.duration_s, body.resolution,
            tpl_id, body.selected_quote, body.selected_hook, body.supporting_message,
            body.closing_statement, body.script_text,
            json.dumps(body.voice_config), json.dumps(body.subtitle_config), json.dumps(body.visual_config),
            now, now,
        ),
    )
    if body.scenes:
        _save_project_scenes(pid, body.scenes)
    _sync_project_assets(pid, body.background_asset_id, body.music_asset_id)
    return {"project": _hydrate_project(db.one("SELECT * FROM quote_projects WHERE id=?", (pid,)))}


def _sync_project_assets(project_id: str, bg_id: str | None, music_id: str | None) -> None:
    now = db.now()
    conn = db.conn()
    if bg_id is not None:
        conn.execute("DELETE FROM project_assets WHERE project_id=? AND role='background'", (project_id,))
        if bg_id and db.one("SELECT 1 FROM media_assets WHERE id=?", (bg_id,)):
            conn.execute(
                "INSERT INTO project_assets (id, project_id, asset_id, role, crop_json, created_at) VALUES (?,?,?,'background','{}',?)",
                (db.new_id(), project_id, bg_id, now),
            )
    if music_id is not None:
        conn.execute("DELETE FROM project_assets WHERE project_id=? AND role='music'", (project_id,))
        if music_id and db.one("SELECT 1 FROM media_assets WHERE id=?", (music_id,)):
            conn.execute(
                "INSERT INTO project_assets (id, project_id, asset_id, role, crop_json, created_at) VALUES (?,?,?,'music','{}',?)",
                (db.new_id(), project_id, music_id, now),
            )
    conn.commit()


@router.get("/projects/{pid}")
def get_project(pid: str):
    p = db.one("SELECT * FROM quote_projects WHERE id=?", (pid,))
    if not p:
        raise HTTPException(404, "Project tidak ditemukan")
    return {"project": _hydrate_project(p)}


@router.put("/projects/{pid}")
def update_project(pid: str, body: dict[str, Any]):
    p = db.one("SELECT * FROM quote_projects WHERE id=?", (pid,))
    if not p:
        raise HTTPException(404, "Project tidak ditemukan")
    fields: dict[str, Any] = {}
    for k in (
        "title", "niche_id", "topic", "language", "tone", "target_audience",
        "duration_s", "resolution", "template_id", "selected_quote", "selected_hook",
        "supporting_message", "closing_statement", "script_text", "status",
    ):
        if k in body and body[k] is not None:
            fields[k] = body[k]
    for jk in ("voice_config", "subtitle_config", "visual_config"):
        if jk in body and body[jk] is not None:
            fields[jk] = json.dumps(body[jk]) if isinstance(body[jk], dict) else str(body[jk])
    if fields:
        db.update("quote_projects", pid, fields)
    if "scenes" in body and isinstance(body["scenes"], list):
        _save_project_scenes(pid, body["scenes"])
    if "background_asset_id" in body or "music_asset_id" in body:
        _sync_project_assets(pid, body.get("background_asset_id"), body.get("music_asset_id"))
    return {"project": _hydrate_project(db.one("SELECT * FROM quote_projects WHERE id=?", (pid,)))}


@router.post("/projects/{pid}/duplicate")
def duplicate_project(pid: str):
    orig = db.one("SELECT * FROM quote_projects WHERE id=?", (pid,))
    if not orig:
        raise HTTPException(404, "Project tidak ditemukan")
    new_pid = db.new_id()
    now = db.now()
    db.exec_(
        """INSERT INTO quote_projects (id, title, niche_id, topic, language, tone, target_audience,
                                       duration_s, resolution, template_id, selected_quote, selected_hook,
                                       supporting_message, closing_statement, script_text,
                                       voice_config, subtitle_config, visual_config, status, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, 'draft', ?, ?)""",
        (
            new_pid, f"{orig['title']} (Copy)"[:120], orig["niche_id"], orig["topic"],
            orig["language"], orig["tone"], orig["target_audience"], orig["duration_s"], orig["resolution"],
            orig["template_id"], orig["selected_quote"], orig["selected_hook"], orig["supporting_message"],
            orig["closing_statement"], orig["script_text"], orig["voice_config"],
            orig["subtitle_config"], orig["visual_config"], now, now,
        ),
    )
    scenes = db.all_("SELECT * FROM quote_scenes WHERE project_id=? ORDER BY scene_number ASC", (pid,))
    if scenes:
        _save_project_scenes(new_pid, scenes)
    return {"project": _hydrate_project(db.one("SELECT * FROM quote_projects WHERE id=?", (new_pid,)))}


@router.delete("/projects/{pid}")
def delete_project(pid: str):
    if not db.one("SELECT id FROM quote_projects WHERE id=?", (pid,)):
        raise HTTPException(404, "Project tidak ditemukan")
    db.exec_("DELETE FROM quote_projects WHERE id=?", (pid,))
    return {"ok": True, "id": pid}


# ---------- Render Jobs & Outputs ----------

@router.post("/projects/{pid}/render")
def start_project_render(pid: str):
    if not db.one("SELECT id FROM quote_projects WHERE id=?", (pid,)):
        raise HTTPException(404, "Project tidak ditemukan")
    job = _render.create_render_job(pid)
    return {"job": job}


@router.get("/render-jobs/{jid}")
def get_render_job(jid: str):
    job = _render.get_job_status(jid)
    if not job:
        raise HTTPException(404, "Render job tidak ditemukan")
    return {"job": job}


@router.post("/render-jobs/{jid}/cancel")
def cancel_render_job(jid: str):
    if not _render.get_job_status(jid):
        raise HTTPException(404, "Render job tidak ditemukan")
    return {"job": _render.cancel_render_job(jid)}


@router.post("/render-jobs/{jid}/retry")
def retry_render_job(jid: str):
    try:
        return {"job": _render.retry_render_job(jid)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.get("/projects/{pid}/outputs")
def list_project_outputs(pid: str):
    rows = db.all_("SELECT * FROM render_outputs WHERE project_id=? ORDER BY created_at DESC", (pid,))
    return {"outputs": rows}


@router.get("/outputs/{oid}/download")
def download_output(oid: str):
    row = db.one("SELECT * FROM render_outputs WHERE id=?", (oid,))
    if not row:
        raise HTTPException(404, "Output tidak ditemukan")
    p = Path(row["file_path"])
    if not p.is_file():
        raise HTTPException(404, "File video sudah tidak tersedia")
    return FileResponse(
        p,
        media_type="video/mp4",
        headers={"Content-Disposition": f'attachment; filename="{p.name}"'},
    )
