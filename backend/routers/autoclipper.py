"""FastAPI Router lengkap untuk AI Auto Clipper (/api/autoclipper/v1)."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field

from autoclipper import (
    ai_analyzer,
    ai_provider,
    analytics,
    campaign,
    clip_editor,
    clip_selector,
    earnings,
    metadata_generator,
    publishing,
    quality_control,
    queue as ac_queue,
    settings as ac_settings,
    subtitle,
    transcription,
)
from config import PROVIDERS
import db
import keys

router = APIRouter(prefix="/api/autoclipper/v1", tags=["AI Auto Clipper"])


# ---------- Request Models ----------

class AnalyzeIn(BaseModel):
    campaign_id: str | None = None
    provider: str | None = None
    model: str | None = None


class TranscribeSessionIn(BaseModel):
    engine_mode: str | None = None
    force: bool = False


class SelectClipsIn(BaseModel):
    campaign_id: str | None = None
    min_duration_s: float = Field(default=20.0, ge=5.0, le=120.0)
    max_duration_s: float = Field(default=60.0, ge=10.0, le=180.0)
    output_limit: int = Field(default=5, ge=1, le=30)
    use_ai_scoring: bool = True


class MetadataIn(BaseModel):
    language: str = "id"


class PromoteIn(BaseModel):
    format_type: str = "face916"


class AutoEditIn(BaseModel):
    template_id: str | None = "ac-tpl-podcast"
    generate_thumb: bool = True
    thumb_text: str | None = None


class SubtitlePreviewIn(BaseModel):
    style_id: str | None = None
    highlight_keywords: list[str] = Field(default_factory=list)


class CampaignIn(BaseModel):
    name: str = Field(..., min_length=2, max_length=100)
    description: str = ""
    status: str = "draft"
    schedule_cron: str = ""
    target_platforms: list[str] = Field(default_factory=lambda: ["youtube"])
    output_limit: int = Field(default=5, ge=1, le=30)
    rules: dict[str, Any] = Field(default_factory=dict)


class CampaignSourceIn(BaseModel):
    source_type: str = "url"
    source_uri: str = ""
    session_id: str | None = None
    license_verified: bool = False


class CampaignRunIn(BaseModel):
    session_id: str
    language: str = "id"
    auto_edit: bool = False
    run_qc: bool = False


class CampaignRunAsyncIn(BaseModel):
    session_id: str | None = None
    language: str = "id"
    auto_edit: bool = True
    run_qc: bool = True


class FullSessionAutoIn(BaseModel):
    template_id: str | None = None
    whisper_engine: str | None = None
    min_duration_s: float = Field(default=20.0, ge=5.0, le=120.0)
    max_duration_s: float = Field(default=60.0, ge=10.0, le=180.0)
    output_limit: int = Field(default=3, ge=1, le=20)
    language: str = "id"
    auto_edit: bool = True
    run_qc: bool = True


class QCIn(BaseModel):
    campaign_id: str | None = None


class PublishAccountIn(BaseModel):
    platform: str
    account_label: str
    access_token: str
    external_account_id: str = ""
    scopes: str = ""


class PublishJobIn(BaseModel):
    clip_id: str
    account_id: str
    payload: dict[str, Any] = Field(default_factory=dict)
    scheduled_at: str | None = None
    max_attempts: int = Field(default=3, ge=1, le=5)
    run_qc: bool = True
    campaign_id: str | None = None


class AnalyticsRecordIn(BaseModel):
    platform: str = "youtube"
    external_video_id: str = ""
    publishing_job_id: str | None = None
    views: int = 0
    likes: int = 0
    comments: int = 0
    shares: int = 0
    estimated_revenue: float = 0.0


class SyncYouTubeMetricsIn(BaseModel):
    video_id: str
    account_id: str | None = None
    publishing_job_id: str | None = None


class EarningEntryIn(BaseModel):
    campaign_id: str | None = None
    clip_id: str | None = None
    platform: str = "youtube"
    source_type: str = "ad_revenue"
    amount_usd: float = Field(..., ge=0.0)
    note: str = ""
    earned_at: str = ""


# ---------- AI Provider & Settings ----------

@router.get("/ai/providers")
def list_ai_providers():
    return {
        "providers": PROVIDERS,
        "keys": keys.status(PROVIDERS),
    }


@router.get("/ai/usage")
def get_ai_usage(limit: int = 50):
    return ai_provider.get_usage_summary(limit=limit)


@router.get("/settings")
def get_autoclipper_settings():
    return {"settings": ac_settings.get_ac_settings()}


@router.put("/settings")
def put_autoclipper_settings(body: dict[str, Any]):
    try:
        return {"settings": ac_settings.update_ac_settings(body)}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


# ---------- Transcription, Analyzer, Selector, Metadata & Studio ----------

@router.post("/sessions/{session_id}/transcribe")
def transcribe_session_route(session_id: str, body: TranscribeSessionIn | None = None):
    b = body or TranscribeSessionIn()
    try:
        tr = transcription.ensure_session_transcript(session_id, engine_mode=b.engine_mode, force=b.force)
        return {"transcript": {"session_id": session_id, "engine": tr.get("engine"), "created_at": tr.get("created_at")}}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(400, str(exc)) from None


@router.post("/sessions/{session_id}/auto-process")
def auto_process_session_route(session_id: str, body: FullSessionAutoIn | None = None):
    if not db.one("SELECT 1 FROM sessions WHERE id=?", (session_id,)):
        raise HTTPException(404, "Sesi tidak ditemukan")
    b = body or FullSessionAutoIn()
    ac_queue.start_autoclipper_worker()
    job = ac_queue.enqueue_job("full_session_auto", session_id=session_id, payload=b.model_dump())
    return {"job": job}


@router.post("/analyze/{session_id}")
def analyze_session_route(session_id: str, body: AnalyzeIn | None = None):
    b = body or AnalyzeIn()
    try:
        analysis = ai_analyzer.analyze_session(
            session_id,
            campaign_id=b.campaign_id,
            provider_id=b.provider,
            model=b.model,
        )
        return {"analysis": analysis}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.get("/analyses/{analysis_id}")
def get_analysis_route(analysis_id: str):
    a = ai_analyzer.get_analysis(analysis_id)
    if not a:
        raise HTTPException(404, "Hasil analisis tidak ditemukan")
    return {"analysis": a}


@router.get("/sessions/{session_id}/analyses")
def list_session_analyses_route(session_id: str):
    return {"analyses": ai_analyzer.list_session_analyses(session_id)}


@router.post("/analyses/{analysis_id}/select-clips")
def select_clips_route(analysis_id: str, body: SelectClipsIn | None = None):
    b = body or SelectClipsIn()
    try:
        items = clip_selector.select_clips_for_analysis(
            analysis_id,
            campaign_id=b.campaign_id,
            min_duration_s=b.min_duration_s,
            max_duration_s=b.max_duration_s,
            output_limit=b.output_limit,
            use_ai_scoring=b.use_ai_scoring,
        )
        return {"candidates": items}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.get("/analyses/{analysis_id}/candidates")
def list_candidates_route(analysis_id: str):
    return {"candidates": clip_selector.list_candidates(analysis_id)}


@router.post("/candidates/{candidate_id}/metadata")
def generate_candidate_metadata_route(candidate_id: str, body: MetadataIn | None = None):
    b = body or MetadataIn()
    try:
        meta = metadata_generator.generate_metadata_for_candidate(candidate_id, language=b.language)
        return {"metadata": meta}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.post("/candidates/{candidate_id}/promote")
def promote_candidate_route(candidate_id: str, body: PromoteIn | None = None):
    b = body or PromoteIn()
    try:
        clip = clip_selector.promote_candidate_to_clip(candidate_id, format_type=b.format_type)
        return {"clip": clip}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


# ---------- Auto Editor & Subtitle ----------

@router.get("/templates")
def list_clip_templates_route():
    return {"templates": clip_editor.list_clip_templates()}


@router.get("/subtitle/presets")
def list_subtitle_presets_route():
    return {"presets": subtitle.list_subtitle_presets()}


@router.post("/clips/{clip_id}/subtitle-preview")
def subtitle_preview_route(clip_id: str, body: SubtitlePreviewIn | None = None):
    b = body or SubtitlePreviewIn()
    try:
        return subtitle.build_clip_subtitle_ass(clip_id, style_id=b.style_id, highlight_keywords=b.highlight_keywords)
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.post("/clips/{clip_id}/auto-edit")
def auto_edit_clip_route(clip_id: str, body: AutoEditIn | None = None):
    b = body or AutoEditIn()
    try:
        clip = clip_editor.auto_edit_clip(
            clip_id,
            template_id=b.template_id,
            generate_thumb=b.generate_thumb,
            thumb_text=b.thumb_text,
        )
        return {"clip": clip}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except FileNotFoundError as exc:
        raise HTTPException(400, str(exc)) from None
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Auto-edit gagal: {exc}") from None


@router.post("/clips/{clip_id}/auto-edit-async")
def auto_edit_clip_async_route(clip_id: str, body: AutoEditIn | None = None):
    if not db.one("SELECT 1 FROM clips WHERE id=?", (clip_id,)):
        raise HTTPException(404, "Klip tidak ditemukan")
    b = body or AutoEditIn()
    ac_queue.start_autoclipper_worker()
    job = ac_queue.enqueue_job("clip_auto_edit", clip_id=clip_id, payload=b.model_dump())
    return {"job": job}


# ---------- Campaigns ----------

@router.get("/campaigns")
def list_campaigns_route():
    return {"campaigns": campaign.list_campaigns()}


@router.post("/campaigns")
def create_campaign_route(body: CampaignIn):
    try:
        return {"campaign": campaign.create_campaign(body.model_dump())}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.get("/campaigns/{cid}")
def get_campaign_route(cid: str):
    c = campaign.get_campaign(cid)
    if not c:
        raise HTTPException(404, "Campaign tidak ditemukan")
    return {"campaign": c}


@router.put("/campaigns/{cid}")
def update_campaign_route(cid: str, body: dict[str, Any]):
    try:
        return {"campaign": campaign.update_campaign(cid, body)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.delete("/campaigns/{cid}")
def delete_campaign_route(cid: str):
    try:
        campaign.delete_campaign(cid)
        return {"ok": True, "id": cid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.get("/campaigns/{cid}/clips")
def list_campaign_clips_route(cid: str):
    if not campaign.get_campaign(cid):
        raise HTTPException(404, "Campaign tidak ditemukan")
    return {"clips": campaign.list_campaign_clips(cid)}


@router.post("/campaigns/{cid}/sources")
def add_campaign_source_route(cid: str, body: CampaignSourceIn):
    try:
        return {"source": campaign.add_source(cid, body.model_dump())}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.delete("/campaigns/{cid}/sources/{sid}")
def delete_campaign_source_route(cid: str, sid: str):
    try:
        campaign.delete_source(cid, sid)
        return {"ok": True, "id": sid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.post("/campaigns/{cid}/sources/{sid}/ingest")
def ingest_campaign_source_route(cid: str, sid: str):
    if not db.one("SELECT 1 FROM campaign_sources WHERE id=? AND campaign_id=?", (sid, cid)):
        raise HTTPException(404, "Sumber campaign tidak ditemukan")
    ac_queue.start_autoclipper_worker()
    job = ac_queue.enqueue_job("source_ingest", campaign_id=cid, source_id=sid, payload={"run_campaign": True})
    return {"job": job}


@router.post("/campaigns/{cid}/run")
def run_campaign_route(cid: str, body: CampaignRunIn):
    try:
        return campaign.run_campaign_for_session(
            cid,
            body.session_id,
            language=body.language,
            auto_edit=body.auto_edit,
            run_qc=body.run_qc,
        )
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/campaigns/{cid}/run-async")
def run_campaign_async_route(cid: str, body: CampaignRunAsyncIn | None = None):
    if not campaign.get_campaign(cid):
        raise HTTPException(404, "Campaign tidak ditemukan")
    b = body or CampaignRunAsyncIn()
    ac_queue.start_autoclipper_worker()
    job = ac_queue.enqueue_job(
        "campaign_run",
        campaign_id=cid,
        session_id=b.session_id,
        payload=b.model_dump(),
    )
    return {"job": job}


# ---------- Persistent Queue Center (autoclipper_jobs) ----------

@router.get("/jobs")
def list_ac_jobs_route(campaign_id: str | None = None, limit: int = 50):
    return {"jobs": ac_queue.list_jobs(campaign_id=campaign_id, limit=limit)}


@router.get("/jobs/{jid}")
def get_ac_job_route(jid: str):
    j = ac_queue.get_job(jid)
    if not j:
        raise HTTPException(404, "Job tidak ditemukan")
    return {"job": j}


@router.post("/jobs/{jid}/cancel")
def cancel_ac_job_route(jid: str):
    try:
        return {"job": ac_queue.cancel_job(jid)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/jobs/{jid}/retry")
def retry_ac_job_route(jid: str):
    try:
        ac_queue.start_autoclipper_worker()
        return {"job": ac_queue.retry_job(jid)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


# ---------- Quality Control ----------

@router.post("/clips/{clip_id}/qc")
def qc_clip_route(clip_id: str, body: QCIn | None = None):
    b = body or QCIn()
    try:
        return {"qc": quality_control.validate_clip_qc(clip_id, campaign_id=b.campaign_id)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


# ---------- Publishing Center ----------

@router.get("/publishing/accounts")
def list_pub_accounts_route():
    return {"accounts": publishing.list_accounts()}


@router.post("/publishing/accounts")
def connect_pub_account_route(body: PublishAccountIn):
    try:
        return {"account": publishing.connect_account(**body.model_dump())}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.delete("/publishing/accounts/{aid}")
def disconnect_pub_account_route(aid: str):
    try:
        publishing.disconnect_account(aid)
        return {"ok": True, "id": aid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.get("/publishing/jobs")
def list_pub_jobs_route():
    return {"jobs": publishing.list_publish_jobs()}


@router.post("/publishing/jobs")
def create_pub_job_route(body: PublishJobIn):
    try:
        publishing.start_publish_worker()
        return {"job": publishing.create_publish_job(**body.model_dump())}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/publishing/jobs/{jid}/cancel")
def cancel_pub_job_route(jid: str):
    try:
        return {"job": publishing.cancel_publish_job(jid)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/publishing/jobs/{jid}/retry")
def retry_pub_job_route(jid: str):
    try:
        publishing.start_publish_worker()
        return {"job": publishing.retry_publish_job(jid)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None


@router.get("/publishing/jobs/{jid}/logs")
def list_pub_job_logs_route(jid: str):
    return {"logs": publishing.list_job_logs(jid)}


# ---------- Analytics & Earnings ----------

@router.get("/analytics/summary")
def analytics_summary_route():
    return analytics.get_analytics_summary()


@router.post("/analytics/record")
def analytics_record_route(body: AnalyticsRecordIn):
    try:
        return {"record": analytics.record_metrics(**body.model_dump())}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.post("/analytics/sync-youtube")
def analytics_sync_youtube_route(body: SyncYouTubeMetricsIn):
    tok = None
    if body.account_id:
        acc = db.one("SELECT keyring_ref FROM publishing_accounts WHERE id=?", (body.account_id,))
        if acc:
            tok = keys.get(acc["keyring_ref"])
    if not tok:
        yt_acc = db.one("SELECT keyring_ref FROM publishing_accounts WHERE platform='youtube' LIMIT 1")
        if yt_acc:
            tok = keys.get(yt_acc["keyring_ref"])
    if not tok:
        raise HTTPException(400, "Token akun YouTube belum tersedia di Publishing Center")
    try:
        return {"record": analytics.sync_youtube_metrics(body.video_id, tok, publishing_job_id=body.publishing_job_id)}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
    except RuntimeError as exc:
        raise HTTPException(502, str(exc)) from None


@router.get("/earnings/summary")
def earnings_summary_route():
    return earnings.get_full_earnings_report()


@router.post("/earnings/entries")
def add_earning_entry_route(body: EarningEntryIn):
    try:
        return {"entry": earnings.add_earning_entry(body.model_dump())}
    except ValueError as exc:
        raise HTTPException(400, str(exc)) from None


@router.delete("/earnings/entries/{eid}")
def delete_earning_entry_route(eid: str):
    try:
        earnings.delete_earning_entry(eid)
        return {"ok": True, "id": eid}
    except KeyError as exc:
        raise HTTPException(404, str(exc)) from None
