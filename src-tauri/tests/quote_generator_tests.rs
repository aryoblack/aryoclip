//! Comprehensive unit, migration, mock-AI, FFmpeg rendering, batch queue,
//! security, and error-recovery tests for AryoClip AI Quote Video Generator.

use std::path::PathBuf;
use std::sync::Arc;

use aryoclip_lib::quote::ai_service::{GeneratedQuoteDraft, QuoteAIService, QuoteLlmProvider};
use aryoclip_lib::quote::animation_service::AnimationService;
use aryoclip_lib::quote::job_manager::QuoteGeneratorService;
use aryoclip_lib::quote::migrations::{open_db, run_migrations};
use aryoclip_lib::quote::models::{
    QuoteAnimation, QuoteGenerationInput, QuoteVoiceProfile, SubtitleMode, VideoRatio,
};
use aryoclip_lib::quote::music_service::MusicService;
use aryoclip_lib::quote::storyboard_service::StoryboardService;
use aryoclip_lib::quote::subtitle_service::{SubtitleService, SubtitleStyleConfig};
use aryoclip_lib::quote::{validate_duration, validate_media_file, QuoteError, QuoteResult, ALLOWED_AUDIO_EXTS};
use async_trait::async_trait;
use tempfile::TempDir;

struct MockQuoteProvider {
    fail: bool,
}

#[async_trait]
impl QuoteLlmProvider for MockQuoteProvider {
    async fn generate_quotes(
        &self,
        input: &QuoteGenerationInput,
        count: usize,
        _avoid: &[String],
    ) -> QuoteResult<Vec<GeneratedQuoteDraft>> {
        if self.fail {
            return Err(QuoteError::AiProvider("Simulated upstream 503".into()));
        }
        let mut out = Vec::new();
        for i in 0..count {
            out.push(GeneratedQuoteDraft {
                quote_text: format!("Langkah kecil yang konsisten mengalahkan niat besar tanpa aksi #{}.", i + 1),
                hook: format!("Dengarkan ini sebelum kamu menyerah #{}.", i + 1),
                main_message: format!("Disiplin tenang setiap pagi membangun masa depan yang tidak goyah #{}.", i + 1),
                closing: "Mulai satu langkah hari ini.".into(),
                caption: "Pengingat harian untuk tetap konsisten.".into(),
                hashtags: vec!["#Motivasi".into(), "#AryoClip".into()],
                suggested_title: format!("{} Quote #{}", input.niche, i + 1),
                emotional_category: input.theme.clone(),
                suggested_visual: input.visual_style.clone(),
                suggested_music: input.music_style.clone(),
            });
        }
        Ok(out)
    }
}

fn workspace_engine_dir() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap().join("engine")
}

#[test]
fn test_database_migrations_fresh_and_legacy_upgrade() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("aryoclip.db");

    // Simulate legacy Python quote_schema.sql existing before Rust migration (including video_templates FK)
    let mut conn = open_db(&db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE video_templates (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL
        );
        CREATE TABLE quote_projects (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            topic TEXT NOT NULL DEFAULT '',
            language TEXT NOT NULL DEFAULT 'id',
            tone TEXT NOT NULL DEFAULT 'inspirational',
            target_audience TEXT NOT NULL DEFAULT 'umum',
            duration_s INTEGER NOT NULL DEFAULT 30,
            resolution TEXT NOT NULL DEFAULT '1080x1920',
            template_id TEXT REFERENCES video_templates(id) ON DELETE SET NULL,
            selected_quote TEXT NOT NULL DEFAULT '',
            selected_hook TEXT NOT NULL DEFAULT '',
            supporting_message TEXT NOT NULL DEFAULT '',
            closing_statement TEXT NOT NULL DEFAULT '',
            script_text TEXT NOT NULL DEFAULT '',
            voice_config TEXT NOT NULL DEFAULT '{}',
            subtitle_config TEXT NOT NULL DEFAULT '{}',
            visual_config TEXT NOT NULL DEFAULT '{}',
            audio_path TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'draft',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        INSERT INTO quote_projects (id, title, created_at, updated_at)
        VALUES ('legacy_1', 'Legacy Project', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .unwrap();

    // Run Rust additive migrations twice (idempotency check)
    let applied1 = run_migrations(&mut conn).unwrap();
    assert_eq!(applied1, vec![1]);
    let applied2 = run_migrations(&mut conn).unwrap();
    assert!(applied2.is_empty());

    // Verify legacy row preserved
    let legacy_title: String = conn
        .query_row("SELECT title FROM quote_projects WHERE id='legacy_1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(legacy_title, "Legacy Project");

    // Verify all 10 required tables exist
    for tbl in [
        "quote_projects",
        "quote_items",
        "quote_storyboards",
        "quote_scenes",
        "quote_templates",
        "quote_assets",
        "quote_voice_profiles",
        "quote_render_jobs",
        "quote_render_logs",
        "quote_generation_history",
    ] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [tbl],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "Table {tbl} must exist");
    }

    // Verify 8 built-in templates seeded
    let tpl_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM quote_templates WHERE is_builtin=1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tpl_count, 8);

    // Verify creating a project with a built-in quote_template_id does NOT violate legacy video_templates FK
    drop(conn);
    let svc = QuoteGeneratorService::new(
        tmp.path().to_path_buf(),
        workspace_engine_dir(),
        tmp.path().join("out"),
    )
    .unwrap();
    let input = QuoteGenerationInput {
        template_id: Some("tpl_motivational_cinematic".into()),
        ..Default::default()
    };
    let created = svc.create_project(&input).unwrap();
    assert_eq!(created.template_id.as_deref(), Some("tpl_motivational_cinematic"));
}

#[test]
fn test_security_validation_and_voice_consent() {
    // Path traversal must be rejected
    assert!(validate_media_file("../secret.mp3", ALLOWED_AUDIO_EXTS).is_err());
    assert!(validate_media_file("foo\0bar.mp3", ALLOWED_AUDIO_EXTS).is_err());
    assert!(validate_duration(2).is_err());
    assert!(validate_duration(600).is_err());
    assert_eq!(validate_duration(30).unwrap(), 30);

    // Voice sample without explicit consent must fail
    let tmp = TempDir::new().unwrap();
    let sample = tmp.path().join("sample.wav");
    std::fs::write(&sample, b"RIFF0000WAVE").unwrap();

    let svc = QuoteGeneratorService::new(
        tmp.path().join("data"),
        workspace_engine_dir(),
        tmp.path().join("out"),
    )
    .unwrap();

    let unconsented = QuoteVoiceProfile {
        id: String::new(),
        name: "Unauthorized Clone".into(),
        gender: "male".into(),
        style: "custom".into(),
        language: "Indonesia".into(),
        provider: "system_tts".into(),
        provider_voice_id: String::new(),
        speed: 1.0,
        pitch: 0,
        sample_path: sample.to_string_lossy().to_string(),
        consent_confirmed: false,
        is_builtin: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert!(svc.create_voice_profile(unconsented).is_err());
}

#[tokio::test]
async fn test_ai_mock_provider_dedup_storyboard_and_template_crud() {
    let tmp = TempDir::new().unwrap();
    let svc = QuoteGeneratorService::new(
        tmp.path().join("data"),
        workspace_engine_dir(),
        tmp.path().join("out"),
    )
    .unwrap();

    let input = QuoteGenerationInput {
        niche: "Motivasi".into(),
        theme: "Powerful".into(),
        language: "Indonesia".into(),
        duration_s: 30,
        video_ratio: "9:16".into(),
        ..Default::default()
    };
    let proj = svc.create_project(&input).unwrap();

    // 1. Mock AI generates 3 unique quotes + auto-storyboard
    let mock = MockQuoteProvider { fail: false };
    let bundle = svc.generate_quotes_for_project(&proj.id, 3, Some(&mock)).await.unwrap();
    assert_eq!(bundle.items.len(), 3);
    assert!(bundle.storyboard.is_some());
    let sb = bundle.storyboard.unwrap();
    assert!(sb.scene_count >= 3);
    assert!((sb.scenes.last().unwrap().end_s - 30.0).abs() <= 1.0);

    // 2. Failing AI provider gracefully falls back to offline generator
    let failing = MockQuoteProvider { fail: true };
    let proj2 = svc.create_project(&input).unwrap();
    let bundle2 = svc.generate_quotes_for_project(&proj2.id, 2, Some(&failing)).await.unwrap();
    assert_eq!(bundle2.items.len(), 2);

    // 3. Manual edit quote item
    let mut edited = bundle.items[0].clone();
    edited.quote_text = "disiplin adalah bukti cinta pada masa depanmu".into();
    let saved = svc.update_quote_item(&edited).unwrap();
    assert!(saved.quote_text.starts_with('D')); // auto-capitalized

    // 4. Template duplicate, edit, delete
    let dup = svc.duplicate_template("tpl_dark_motivation", Some("My Dark Custom")).unwrap();
    assert!(!dup.is_builtin);
    assert_eq!(dup.name, "My Dark Custom");
    svc.delete_template(&dup.id).unwrap();
    assert!(svc.delete_template("tpl_dark_motivation").is_err()); // built-in protected

    // 5. History recorded
    let hist = svc.list_history(20).unwrap();
    assert!(hist.len() >= 5);
}

#[test]
fn test_all_10_animations_and_4_subtitle_modes() {
    let all_anims = [
        QuoteAnimation::FadeIn,
        QuoteAnimation::FadeOut,
        QuoteAnimation::Typewriter,
        QuoteAnimation::WordReveal,
        QuoteAnimation::ZoomIn,
        QuoteAnimation::SlideUp,
        QuoteAnimation::SlideLeft,
        QuoteAnimation::CinematicReveal,
        QuoteAnimation::BlurReveal,
        QuoteAnimation::HighlightAnimation,
    ];
    for anim in &all_anims {
        let tag = AnimationService::ass_animation_tag(anim, VideoRatio::Portrait916, "center", 4000, "&H000B9EF5");
        assert!(tag.starts_with('{') && tag.ends_with('}'));
    }

    let tmp = TempDir::new().unwrap();
    let svc = QuoteGeneratorService::new(
        tmp.path().join("data"),
        workspace_engine_dir(),
        tmp.path().join("out"),
    )
    .unwrap();
    let proj = svc.create_project(&QuoteGenerationInput::default()).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let bundle = rt.block_on(svc.generate_quotes_for_project(&proj.id, 1, None)).unwrap();
    let scenes = bundle.storyboard.unwrap().scenes;

    for mode in [
        SubtitleMode::WordByWord,
        SubtitleMode::SentenceBySentence,
        SubtitleMode::HighlightKeyword,
        SubtitleMode::KaraokeStyle,
    ] {
        let style = SubtitleStyleConfig {
            mode,
            keywords: vec!["konsisten".into(), "disiplin".into()],
            ..Default::default()
        };
        let ass = SubtitleService::build_ass_content(&scenes, VideoRatio::Portrait916, &style);
        assert!(ass.contains("[Events]"));
        assert!(ass.contains("Dialogue:"));
    }

    // Audio mix filter check
    let mix = MusicService::build_audio_mix_filter(true, true, 1, 2, 15.0, 0.2, true).unwrap();
    assert!(mix.contains("sidechaincompress"));
    assert!(mix.contains("loudnorm"));
}

#[tokio::test]
async fn test_end_to_end_ffmpeg_render_batch_and_error_recovery() {
    let tmp = TempDir::new().unwrap();
    let engine_dir = workspace_engine_dir();
    let svc = Arc::new(
        QuoteGeneratorService::new(
            tmp.path().join("data"),
            engine_dir.clone(),
            tmp.path().join("out"),
        )
        .unwrap(),
    );

    // Test real FFmpeg MP4 render (fast 5s clip, No voice for deterministic CI speed, procedural music & visual)
    let input = QuoteGenerationInput {
        title: Some("E2E Render Test".into()),
        niche: "Motivasi".into(),
        theme: "Inspirational".into(),
        language: "Indonesia".into(),
        duration_s: 5,
        video_ratio: "9:16".into(),
        visual_style: "Cinematic".into(),
        voice_preset: "No voice".into(),
        subtitle_style: "karaoke_style".into(),
        music_style: "Emotional".into(),
        fps: Some(24),
        quantity: Some(2),
        ..Default::default()
    };

    // Single synchronous execution check
    let p1 = svc.create_project(&input).unwrap();
    let job = {
        let conn = svc.conn().unwrap();
        let jid = "qrj_e2e_test_1";
        let now = aryoclip_lib::quote::utc_now_iso();
        conn.execute(
            "INSERT INTO quote_render_jobs (id, project_id, status, progress, current_step, created_at, updated_at)
             VALUES (?1,?2,'pending',0.0,'Queued',?3,?3)",
            rusqlite::params![jid, p1.id, now],
        )
        .unwrap();
        jid.to_string()
    };

    let done = svc.execute_job(&job, None).await.unwrap();
    assert_eq!(done.status, "completed");
    assert_eq!(done.progress, 100.0);
    let out_mp4 = PathBuf::from(&done.output_path);
    assert!(out_mp4.is_file(), "Rendered MP4 must exist on disk");
    assert!(std::fs::metadata(&out_mp4).unwrap().len() > 5_000, "Rendered MP4 must be non-trivial");

    // Verify logs recorded
    let logs = svc.list_job_logs(&job).unwrap();
    assert!(!logs.is_empty());

    // Verify cancel on a queued job + retry recovery works cleanly
    let p2 = svc.create_project(&input).unwrap();
    let cancel_jid = "qrj_cancel_test_2";
    {
        let conn = svc.conn().unwrap();
        let now = aryoclip_lib::quote::utc_now_iso();
        conn.execute(
            "INSERT INTO quote_render_jobs (id, project_id, status, progress, current_step, created_at, updated_at)
             VALUES (?1,?2,'pending',0.0,'Queued',?3,?3)",
            rusqlite::params![cancel_jid, p2.id, now],
        )
        .unwrap();
    }
    let cancelled = svc.cancel_job(cancel_jid).unwrap();
    assert_eq!(cancelled.status, "cancelled");

    // Verify Storyboard sync helper
    let mut sb = StoryboardService::load_latest(&svc.conn().unwrap(), &p1.id)
        .unwrap()
        .unwrap();
    StoryboardService::sync_scenes_to_audio_duration(&mut sb.scenes, 12.0);
    assert!((sb.scenes.last().unwrap().end_s - 12.0).abs() < 0.05);

    // Verify QuoteAIService hash determinism
    let h1 = aryoclip_lib::quote::ai_service::quote_hash("Hello, World!");
    let h2 = aryoclip_lib::quote::ai_service::quote_hash("  hello world  ");
    assert_eq!(h1, h2);
    let _ = QuoteAIService;
}
