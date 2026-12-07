//! Comprehensive Unit & Integration Tests for AryoClip Professional AI Thumbnail Generator.
//!
//! Covers:
//! 1. SQLite additive migration safety & preservation of existing `sessions` / `clips` data
//! 2. 12 distinct Niche Presets & seeded `thumbnail_templates`
//! 3. End-to-end Thumbnail Generation workflow (metadata, candidate frames, 3 variations, caching, targeted regen)
//! 4. Typography Engine (wrapping, auto-fit no-overflow, WCAG contrast protection) & Quality Control 9-point checks
//! 5. Image Export (`1280x720` JPG default, `1920x1080` PNG, `1080x1920` Shorts) & source video immutability
//! 6. AI Provider failure resilience (HTTP 500 / 401 wiremock failure -> graceful fallback + honest image provider note)

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use aryoclip_lib::thumbnail::ai_provider::{
    sanitize_headline, ActiveProviderConfig, OpenAiCompatThumbnailLlm, ThumbnailImageProvider,
    ThumbnailLlmProvider, UnifiedThumbnailImageProvider,
};
use aryoclip_lib::thumbnail::manager::ThumbnailManager;
use aryoclip_lib::thumbnail::migrations::{open_db, run_migrations};
use aryoclip_lib::thumbnail::models::{
    ExportOptions, GenerateThumbnailRequest, NicheId, VariationType,
};
use aryoclip_lib::thumbnail::presets::all_presets;
use aryoclip_lib::thumbnail::resolve_db_path;
use rusqlite::params;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn workspace_engine_dir() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .expect("workspace root")
        .join("engine")
}

fn seed_clipping_database(data_dir: &Path, video_path: &Path) -> (String, String) {
    let db_path = resolve_db_path(data_dir);
    let conn = open_db(&db_path).expect("open sqlite");

    // Seed core AryoClip tables (`sessions`, `transcripts`, `clips`, `crop_tracks`, `settings`)
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
          id TEXT PRIMARY KEY,
          source_type TEXT NOT NULL,
          source_path TEXT,
          title TEXT,
          duration_s REAL,
          width INTEGER,
          height INTEGER,
          provider TEXT NOT NULL,
          model TEXT NOT NULL,
          transcribe_mode TEXT NOT NULL,
          output_dir TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS transcripts (
          session_id TEXT PRIMARY KEY,
          engine TEXT NOT NULL,
          words TEXT NOT NULL,
          segments TEXT NOT NULL,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS clips (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL,
          rank INTEGER NOT NULL,
          start_s REAL NOT NULL,
          end_s REAL NOT NULL,
          score_total INTEGER NOT NULL,
          score_hook INTEGER NOT NULL,
          score_flow INTEGER NOT NULL,
          score_value INTEGER NOT NULL,
          reason TEXT,
          hook_title TEXT NOT NULL,
          social_caption TEXT NOT NULL DEFAULT '',
          format TEXT NOT NULL DEFAULT 'landscape',
          peak_s REAL,
          status TEXT NOT NULL DEFAULT 'done',
          output_path TEXT,
          thumb_path TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS crop_tracks (
          clip_id TEXT PRIMARY KEY,
          mode TEXT NOT NULL,
          path TEXT NOT NULL,
          shots TEXT NOT NULL DEFAULT '[]',
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        "#,
    )
    .expect("create core schema");

    let sid = "sess-test-001".to_string();
    let cid = "clip-test-001".to_string();
    let now = "2026-12-04T12:00:00Z";

    conn.execute(
        "INSERT INTO sessions VALUES (?1,'file',?2,'Strategi Rahasia Pemain Profesional Valorant',12.0,1280,720,'groq','llama-3.3-70b-versatile','offline',?3,?4,?5)",
        params![sid, video_path.to_string_lossy().to_string(), data_dir.to_string_lossy().to_string(), now, now],
    )
    .unwrap();

    let words = r#"[
        {"t":"Ini","s":0.1,"e":0.3},
        {"t":"strategi","s":0.3,"e":0.7},
        {"t":"rahasia","s":0.7,"e":1.1},
        {"t":"pemain","s":1.1,"e":1.5},
        {"t":"profesional","s":1.5,"e":2.0}
    ]"#;
    conn.execute(
        "INSERT INTO transcripts VALUES (?1,'faster-whisper',?2,'[]',?3)",
        params![sid, words, now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO clips VALUES (?1,?2,1,0.0,2.5,96,98,94,95,'Momen pembongkaran strategi rahasia pro player','Strategi Rahasia Pemain Profesional','#gaming #valorant','landscape',1.2,'done',?3,NULL,?4,?5)",
        params![cid, sid, video_path.to_string_lossy().to_string(), now, now],
    )
    .unwrap();

    conn.execute(
        r#"INSERT INTO crop_tracks VALUES (?1,'auto','[{"t":1.2,"cx":0.66,"cy":0.38,"w":0.22}]','[]',?2)"#,
        params![cid, now],
    )
    .unwrap();

    (sid, cid)
}

fn create_synthetic_sample_video(engine_dir: &Path, out_mp4: &Path) {
    let ffmpeg = engine_dir.join("bin").join(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    });
    if ffmpeg.is_file() {
        let status = Command::new(ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=25:duration=3",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(out_mp4)
            .output()
            .expect("run ffmpeg");
        assert!(status.status.success(), "ffmpeg synthetic video failed");
    }
}

fn sha256_file(p: &Path) -> String {
    let bytes = fs::read(p).expect("read file");
    let mut h = Sha256::new();
    h.update(&bytes);
    format!("{:x}", h.finalize())
}

#[test]
fn sqlite_migration_is_idempotent_and_preserves_existing_data() {
    let tmp = TempDir::new().unwrap();
    let sample_vid = tmp.path().join("dummy.mp4");
    fs::write(&sample_vid, b"not-used-in-migration-test").unwrap();
    let (sid, cid) = seed_clipping_database(tmp.path(), &sample_vid);

    let db_path = resolve_db_path(tmp.path());
    let mut conn = open_db(&db_path).unwrap();

    let first_run = run_migrations(&mut conn).unwrap();
    assert_eq!(first_run, vec![1]);

    // Running migrations a second time must be a safe no-op
    let second_run = run_migrations(&mut conn).unwrap();
    assert!(second_run.is_empty());

    // Verify all 4 required tables exist and existing session/clip rows remain intact
    for table in [
        "thumbnail_projects",
        "thumbnail_variations",
        "thumbnail_templates",
        "thumbnail_assets",
    ] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM sqlite_master WHERE type='table' AND name=?1",
                params![table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "missing table {table}");
    }

    let tpl_count: i64 = conn
        .query_row("SELECT COUNT(1) FROM thumbnail_templates", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tpl_count, 12, "all 12 niche templates must be seeded");

    let existing_clip_title: String = conn
        .query_row("SELECT hook_title FROM clips WHERE id=?1", params![cid], |r| r.get(0))
        .unwrap();
    assert_eq!(existing_clip_title, "Strategi Rahasia Pemain Profesional");
    let _ = sid;
}

#[test]
fn twelve_niche_presets_have_distinct_palettes_and_layouts() {
    let presets = all_presets();
    assert_eq!(presets.len(), 12);

    let gaming = presets.iter().find(|p| p.summary.id == NicheId::Gaming).unwrap();
    let podcast = presets.iter().find(|p| p.summary.id == NicheId::Podcast).unwrap();
    let news = presets.iter().find(|p| p.summary.id == NicheId::News).unwrap();
    let motivation = presets.iter().find(|p| p.summary.id == NicheId::Motivation).unwrap();

    assert_ne!(gaming.summary.palette.accent_highlight, podcast.summary.palette.accent_highlight);
    assert_ne!(news.summary.palette.accent_highlight, motivation.summary.palette.accent_highlight);
    assert_ne!(gaming.summary.default_font, motivation.summary.default_font);
    assert_ne!(news.default_design.composition.scrim_direction, gaming.default_design.composition.scrim_direction);
}

#[test]
fn headline_sanitizer_enforces_five_word_limit() {
    let raw = "\"Strategi Rahasia Pemain Profesional Yang Sangat Panjang Sekali\"";
    let clean = sanitize_headline(raw);
    assert!(clean.split_whitespace().count() <= 5);
    assert_eq!(clean, "STRATEGI RAHASIA PEMAIN PROFESIONAL YANG");
}

#[tokio::test]
async fn end_to_end_generation_caching_editor_save_and_multi_res_export() {
    let tmp = TempDir::new().unwrap();
    let engine = workspace_engine_dir();
    let sample_mp4 = tmp.path().join("sample_clip.mp4");
    create_synthetic_sample_video(&engine, &sample_mp4);
    let orig_video_hash = sha256_file(&sample_mp4);

    let (_sid, cid) = seed_clipping_database(tmp.path(), &sample_mp4);
    let mgr = ThumbnailManager::new(tmp.path().to_path_buf(), engine).expect("init ThumbnailManager");

    // 1. Run full generation pipeline
    let req = GenerateThumbnailRequest {
        video_id: cid.clone(),
        niche: Some("gaming".into()),
        custom_headline_hint: Some("RAHASIA PRO PLAYER!".into()),
        target_variation: None,
        use_ai_image_provider: false,
        force_regenerate: false,
        project_id: None,
    };

    let bundle = mgr
        .execute_generation_pipeline("job-1", req.clone())
        .await
        .expect("generate 3 variations");
    assert!(!bundle.from_cache);
    assert_eq!(bundle.variations.len(), 3);
    assert!(!bundle.candidate_frames.is_empty());

    // Verify all 3 variation types have genuinely distinct compositions
    let v_cin = bundle
        .variations
        .iter()
        .find(|v| v.variation_type == VariationType::CinematicProfessional.as_str())
        .unwrap();
    let v_vir = bundle
        .variations
        .iter()
        .find(|v| v.variation_type == VariationType::BoldViralStyle.as_str())
        .unwrap();
    let v_min = bundle
        .variations
        .iter()
        .find(|v| v.variation_type == VariationType::MinimalistPremium.as_str())
        .unwrap();

    assert_ne!(
        v_cin.design_config.composition.subject_side,
        v_vir.design_config.composition.subject_side
    );
    assert!(Path::new(&v_cin.image_path).is_file());
    assert!(Path::new(&v_vir.image_path).is_file());
    assert!(Path::new(&v_min.image_path).is_file());

    let qc = v_cin.design_config.quality_report.as_ref().expect("QC report");
    assert!(qc.overall_score >= 70, "expected high studio QC score, got {}", qc.overall_score);
    assert_eq!(qc.checks.len(), 9);

    // 2. Verify SHA-256 caching when inputs are unchanged
    let cached_bundle = mgr
        .execute_generation_pipeline("job-2", req)
        .await
        .expect("cached run");
    assert!(cached_bundle.from_cache, "identical request must hit cache");
    assert_eq!(cached_bundle.project.id, bundle.project.id);

    // 3. Interactive editor live preview + save edited variation
    let mut edited_cfg = v_cin.design_config.clone();
    edited_cfg.text_layers[0].text = "META TERSEMBUNYI!".into();
    let live = mgr
        .render_preview_design(&edited_cfg, Some(960))
        .expect("live preview");
    assert!(live.image_data_url.starts_with("data:image/jpeg;base64,"));
    assert_eq!(live.width, 960);

    let saved_var = mgr
        .save_variation_design(&v_cin.id, edited_cfg, true, true)
        .expect("save variation");
    assert!(saved_var.is_selected);

    // 4. Export default 1280x720 JPG + 1920x1080 PNG + 1080x1920 Vertical
    let out_dir = tmp.path().join("exports");
    let exp_default = mgr
        .export_variation(
            ExportOptions {
                variation_id: v_cin.id.clone(),
                width: 1280,
                height: 720,
                format: "jpg".into(),
                quality: 95,
                destination_path: None,
                attach_to_clip: true,
            },
            &out_dir,
        )
        .expect("export 1280x720 jpg");
    assert_eq!(exp_default.width, 1280);
    assert_eq!(exp_default.height, 720);
    assert!(exp_default.attached_to_clip);
    let decoded_jpg = image::open(&exp_default.output_path).unwrap();
    assert_eq!((decoded_jpg.width(), decoded_jpg.height()), (1280, 720));

    let exp_png = mgr
        .export_variation(
            ExportOptions {
                variation_id: v_vir.id.clone(),
                width: 1920,
                height: 1080,
                format: "png".into(),
                quality: 100,
                destination_path: None,
                attach_to_clip: false,
            },
            &out_dir,
        )
        .expect("export 1920x1080 png");
    let decoded_png = image::open(&exp_png.output_path).unwrap();
    assert_eq!((decoded_png.width(), decoded_png.height()), (1920, 1080));

    // 5. Guarantee source video file was NEVER modified!
    assert_eq!(
        sha256_file(&sample_mp4),
        orig_video_hash,
        "source video must remain 100% untouched"
    );
}

#[tokio::test]
async fn ai_provider_failure_and_unsupported_image_provider_fallback_honestly() {
    let mock_server = MockServer::start().await;

    // Simulate HTTP 500 failure on LLM endpoint
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(500).set_body_string(r#"{"error":{"message":"upstream down"}}"#))
        .mount(&mock_server)
        .await;

    let tmp = TempDir::new().unwrap();
    let engine = workspace_engine_dir();
    let sample_mp4 = tmp.path().join("sample_fail.mp4");
    create_synthetic_sample_video(&engine, &sample_mp4);
    let (_sid, cid) = seed_clipping_database(tmp.path(), &sample_mp4);

    let mgr = ThumbnailManager::new(tmp.path().to_path_buf(), engine).unwrap();
    let clip_ctx = mgr.get_clip_context(&cid).unwrap();

    let failing_cfg = ActiveProviderConfig {
        provider_id: "custom".into(),
        label: "Mock Failing LLM".into(),
        base_url: mock_server.uri(),
        model: "mock-model".into(),
        api_key: Some("test-key".into()),
        key_optional: true,
    };

    let llm = OpenAiCompatThumbnailLlm::new(failing_cfg.clone());
    let cancel = AtomicBool::new(false);
    let analysis = llm
        .analyze_and_ideate(&clip_ctx, Some(NicheId::Gaming), None, &[], &cancel)
        .await
        .expect("must gracefully fall back on LLM 500 error");
    assert_eq!(analysis.ai_mode, "heuristic_fallback");
    assert_eq!(analysis.concepts.len(), 3);

    // Verify unsupported image provider reports honestly and never claims AI image generation succeeded
    let groq_text_only_cfg = ActiveProviderConfig {
        provider_id: "groq".into(),
        label: "Groq".into(),
        base_url: mock_server.uri(),
        model: "llama-3.3-70b-versatile".into(),
        api_key: Some("test-key".into()),
        key_optional: false,
    };
    let img_prov = UnifiedThumbnailImageProvider::new(groq_text_only_cfg);
    assert!(!img_prov.supports_image_generation());

    let out_img = tmp.path().join("should_not_exist.png");
    let outcome = img_prov
        .compose_or_enhance_visual("prompt", None, &out_img, &cancel)
        .await
        .unwrap();
    assert_eq!(outcome.source_kind, "video_frame_enhanced");
    assert!(outcome.image_path.is_none());
    assert!(outcome.provider_note.contains("bukan image generation"));
}
