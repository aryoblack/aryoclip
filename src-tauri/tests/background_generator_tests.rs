use std::path::PathBuf;

use aryoclip_lib::background_generator::migrations::{open_db, run_migrations};
use aryoclip_lib::background_generator::models::{
    BgAspectRatio, EnhancementOptions, GenerateBackgroundRequest, GenerationMode, MotionEffect,
};
use aryoclip_lib::background_generator::motion_engine::MotionEngine;
use aryoclip_lib::background_generator::prompt_engine::{PromptEngine, ANTI_TEXT_NEGATIVE_PROMPT};
use aryoclip_lib::background_generator::repository::BgRepository;
use aryoclip_lib::background_generator::resolve_db_path;
use aryoclip_lib::background_generator::scene_generator::SceneGenerator;
use aryoclip_lib::background_generator::service::BackgroundGeneratorService;
use aryoclip_lib::quote::job_manager::QuoteGeneratorService;
use aryoclip_lib::quote::models::QuoteGenerationInput;
use tempfile::TempDir;

fn workspace_engine_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("engine")
}

#[test]
fn migration_creates_six_tables_and_seeds_fifteen_presets() {
    let dir = TempDir::new().unwrap();
    let db_path = resolve_db_path(dir.path());
    let conn = open_db(&db_path).unwrap();
    run_migrations(&conn).unwrap();
    // Idempotent re-run
    run_migrations(&conn).unwrap();

    for tbl in [
        "background_projects",
        "background_scenes",
        "background_assets",
        "background_generation_jobs",
        "background_provider_settings",
        "background_presets",
    ] {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM sqlite_master WHERE type='table' AND name=?1",
                [tbl],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1, "Table {tbl} must exist");
    }

    let presets = BgRepository::list_presets(&conn).unwrap();
    assert!(presets.len() >= 15, "Expected >= 15 seeded presets, got {}", presets.len());

    let providers = BgRepository::list_providers(&conn).unwrap();
    assert!(providers.len() >= 4, "Expected seeded providers");
}

#[test]
fn prompt_engine_and_smart_matching_enforces_no_text_negative_prompt() {
    let idea_sad = PromptEngine::smart_match_idea(
        "Hujan malam ini membuatku teringat masa lalu yang sedih",
        "Auto",
        "Sad",
        "Emotional",
    );
    assert_eq!(idea_sad.theme, "Emotional");

    let idea_islamic = PromptEngine::smart_match_idea(
        "Bersabarlah dalam doa, ketenangan hati akan datang",
        "Auto",
        "Calm",
        "Islamic",
    );
    assert_eq!(idea_islamic.theme, "Islamic");

    let req = GenerateBackgroundRequest {
        quote_text: "Jangan menyerah sebelum kamu mencapai impianmu.".into(),
        aspect_ratio: "9:16".into(),
        duration: 15,
        ..Default::default()
    };
    let idea = PromptEngine::smart_match_idea(&req.quote_text, &req.theme, &req.mood, &req.style);
    let bundle = PromptEngine::build_prompt_bundle(&req, &idea);
    assert!(bundle.main_prompt.contains("no text"));
    assert!(bundle.main_prompt.contains("no watermark"));
    assert_eq!(bundle.negative_prompt, ANTI_TEXT_NEGATIVE_PROMPT);

    let scenes = SceneGenerator::generate_scenes("bgp_test", &req, &idea, &bundle);
    assert_eq!(scenes.len(), 2);
}

#[tokio::test]
async fn hybrid_generation_offline_fallback_and_quote_integration() {
    let dir = TempDir::new().unwrap();
    let engine_dir = workspace_engine_dir();

    // Seed Quote Video project first
    let qs = QuoteGeneratorService::new(dir.path().to_path_buf(), engine_dir.clone(), dir.path().join("out")).unwrap();
    let qproj = qs
        .create_project(&QuoteGenerationInput {
            title: Some("Test Quote Integration".into()),
            niche: "Motivasi".into(),
            theme: "Inspirational".into(),
            language: "Indonesia".into(),
            duration_s: 10,
            video_ratio: "9:16".into(),
            ..Default::default()
        })
        .unwrap();

    let bg = BackgroundGeneratorService::new(dir.path().to_path_buf(), engine_dir).unwrap();
    let req = GenerateBackgroundRequest {
        quote_project_id: Some(qproj.id.clone()),
        quote_text: "Kesuksesan membutuhkan perjuangan dan keberanian.".into(),
        generation_mode: GenerationMode::Hybrid,
        aspect_ratio: "9:16".into(),
        duration: 6,
        resolution: "720p".into(),
        fps: 24,
        motion_effect: MotionEffect::SlowZoomIn,
        enhancement: EnhancementOptions {
            auto_loop: true,
            dark_overlay: 0.25,
            vignette: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let bundle = bg.generate_background(req).await.expect("hybrid generation should succeed offline via FFmpeg motion fallback");
    assert_eq!(bundle.project.status, "done");
    assert!(!bundle.assets.is_empty());
    let asset = &bundle.assets[0];
    assert!(std::path::Path::new(&asset.local_path).is_file());

    // Asset is protected from deletion while attached to Quote project
    let conn = bg.db().unwrap();
    let del_err = BgRepository::delete_asset_if_unused(&conn, &asset.id);
    assert!(del_err.is_err(), "Attached asset should not be deletable");
}

#[test]
fn motion_engine_renders_valid_mp4_from_still_image() {
    let dir = TempDir::new().unwrap();
    let engine_dir = workspace_engine_dir();
    let png = dir.path().join("plate.png");
    let mp4 = dir.path().join("motion.mp4");

    let img = image::RgbaImage::from_pixel(360, 640, image::Rgba([20, 90, 90, 255]));
    img.save(&png).unwrap();

    MotionEngine::animate_still_image(
        &engine_dir,
        &png,
        &mp4,
        BgAspectRatio::Portrait916,
        "720p",
        24,
        4.0,
        MotionEffect::KenBurns,
        &EnhancementOptions::default(),
    )
    .expect("motion engine should render valid MP4");

    assert!(mp4.is_file());
    assert!(std::fs::metadata(&mp4).unwrap().len() > 1000);
}
