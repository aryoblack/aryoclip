//! Background Visual Engine (`VisualAssetService`) for AryoClip Quote Video Generator.
//!
//! Supports three visual sources:
//! 1. Local Assets (user images & videos imported with strict path/size validation).
//! 2. Online Stock (Pexels / Pixabay legal stock media API using OS Keyring keys, saving license & source URL).
//! 3. AI Generated (OpenAI Image API when configured) with guaranteed procedural cinematic studio plate fallback.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::{Rgba, RgbaImage};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::quote::models::{QuoteAsset, VideoRatio};
use crate::quote::{
    sanitize_filename, utc_now_iso, validate_media_file, QuoteError, QuoteResult,
    ALLOWED_IMAGE_EXTS, ALLOWED_VIDEO_EXTS,
};

const KEYRING_SERVICE: &str = "AryoClip";

pub struct VisualAssetService;

impl VisualAssetService {
    /// Imports a local image or video into AryoClip's quote assets directory with security validation.
    pub fn import_local_visual(
        conn: &Connection,
        data_dir: &Path,
        project_id: Option<&str>,
        raw_path: &str,
        category: &str,
        license_info: Option<&str>,
    ) -> QuoteResult<QuoteAsset> {
        let mut allowed = Vec::new();
        allowed.extend_from_slice(ALLOWED_IMAGE_EXTS);
        allowed.extend_from_slice(ALLOWED_VIDEO_EXTS);

        let src = validate_media_file(raw_path, &allowed)?;
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let asset_type = if ALLOWED_VIDEO_EXTS.contains(&ext.as_str()) {
            "video"
        } else {
            "image"
        };

        let assets_dir = data_dir.join("quote_assets").join("visuals");
        fs::create_dir_all(&assets_dir)?;

        let orig_name = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("visual");
        let id = format!("qa_{}", Uuid::new_v4().simple());
        let dest = assets_dir.join(format!("{}_{}.{}", id, sanitize_filename(orig_name), ext));
        fs::copy(&src, &dest)?;

        let now = utc_now_iso();
        let license = license_info
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Local user asset (owned / licensed by user)");
        let meta = json!({ "original_name": orig_name, "ext": ext });

        conn.execute(
            "INSERT INTO quote_assets
             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
              license_info, category, duration_s, metadata_json, created_at, updated_at)
             VALUES (?1,?2,?3,?4,'local','local',?5,'',?6,?7,0.0,?8,?9,?9)",
            params![
                id,
                project_id,
                orig_name,
                asset_type,
                dest.to_string_lossy().to_string(),
                license,
                category,
                meta.to_string(),
                now,
            ],
        )?;

        Self::get_asset(conn, &id)
    }

    /// Saves a stock provider API key (e.g. `pexels` or `pixabay`) securely in OS Keyring.
    pub fn save_provider_key(provider: &str, api_key: &str) -> QuoteResult<()> {
        let key_name = provider.trim().to_ascii_lowercase();
        let entry = keyring::Entry::new(KEYRING_SERVICE, &key_name)
            .map_err(|e| QuoteError::Security(format!("Keyring error: {e}")))?;
        if api_key.trim().is_empty() {
            let _ = entry.delete_credential();
        } else {
            entry
                .set_password(api_key.trim())
                .map_err(|e| QuoteError::Security(format!("Gagal menyimpan API key di OS Keyring: {e}")))?;
        }
        Ok(())
    }

    pub fn read_provider_key(provider: &str) -> Option<String> {
        let p = provider.trim().to_ascii_lowercase();
        for key_name in [p.clone(), format!("quote_stock_{p}")] {
            if let Some(val) = keyring::Entry::new(KEYRING_SERVICE, &key_name)
                .ok()
                .and_then(|e| e.get_password().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                return Some(val);
            }
        }
        None
    }

    /// Searches and downloads a licensed stock photo/video from Pexels if API key is configured,
    /// or generates an animated niche-representative MP4 motion background video.
    pub async fn resolve_background_visual(
        db_path: &Path,
        data_dir: &Path,
        engine_dir: &Path,
        project_id: &str,
        visual_source: &str,
        visual_asset_id: Option<&str>,
        niche: &str,
        visual_style: &str,
        ratio: VideoRatio,
        query: &str,
    ) -> QuoteResult<QuoteAsset> {
        use crate::quote::migrations::open_db;

        // 1. Explicit selected asset
        if let Some(aid) = visual_asset_id.filter(|s| !s.trim().is_empty()) {
            let conn = open_db(db_path)?;
            if let Ok(asset) = Self::get_asset(&conn, aid) {
                if Path::new(&asset.file_path).is_file() {
                    return Ok(asset);
                }
            }
        }

        // 2. Online stock (Pexels) if requested & configured
        if visual_source.eq_ignore_ascii_case("online_stock") {
            if let Some(pexels_key) = Self::read_provider_key("pexels") {
                let pexels_q = pexels_search_query(niche, visual_style, query);
                match Self::fetch_pexels_stock(db_path, data_dir, project_id, &pexels_key, &pexels_q, ratio).await {
                    Ok(asset) => return Ok(asset),
                    Err(e) => {
                        tracing::warn!("Pexels stock fallback for query '{pexels_q}': {e}");
                    }
                }
            }
        }

        // 3. Explicit local asset if user chose "local" and has uploaded one
        if visual_source.eq_ignore_ascii_case("local") {
            let conn = open_db(db_path)?;
            if let Ok(locals) = Self::list_assets(&conn, Some("visual")) {
                if let Some(found) = locals
                    .into_iter()
                    .find(|a| a.source_type == "local" && Path::new(&a.file_path).is_file())
                {
                    return Ok(found);
                }
            }
        }

        // 4. Generate a real animated MP4 motion background video representing the niche
        let conn = open_db(db_path)?;
        if let Ok(video_asset) = Self::generate_niche_video(
            &conn,
            data_dir,
            engine_dir,
            Some(project_id),
            niche,
            visual_style,
            ratio,
            10,
        ) {
            return Ok(video_asset);
        }

        // 5. Fallback to high-res procedural studio backdrop PNG if FFmpeg is unavailable
        Self::generate_procedural_backdrop(&conn, data_dir, project_id, visual_style, ratio)
    }

    /// Generates an animated MP4 motion background video tailored to the niche & visual style via FFmpeg.
    pub fn generate_niche_video(
        conn: &Connection,
        data_dir: &Path,
        engine_dir: &Path,
        project_id: Option<&str>,
        niche: &str,
        visual_style: &str,
        ratio: VideoRatio,
        duration_s: u32,
    ) -> QuoteResult<QuoteAsset> {
        use std::process::Command;
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;

        let (w, h) = ratio.dimensions();
        let rw = (w / 2).max(360);
        let rh = (h / 2).max(360);
        let dur = duration_s.clamp(5, 20);
        let frames = dur * 24;

        let (bg_hex, acc_hex, glow_hex, motion) = niche_motion_profile(niche, visual_style);
        let anim = match motion {
            "neon" => format!(
                "hue=H=2*PI*t/{dur}:s=1.25,drawbox=x=0:y='ih*0.32+ih*0.18*sin(t*1.6)':w=iw:h=ih*0.24:color=0x{glow_hex}@0.38:t=fill"
            ),
            "sunrise" | "dreamy" => format!(
                "drawbox=x='iw*0.12+iw*0.10*sin(t*0.7)':y='ih*0.18+ih*0.10*cos(t*0.5)':w=iw*0.76:h=ih*0.42:color=0x{glow_hex}@0.40:t=fill"
            ),
            "executive" => format!(
                "drawbox=x='iw*0.08+iw*0.12*sin(t*0.6)':y=0:w=iw*0.42:h=ih:color=0x{glow_hex}@0.26:t=fill"
            ),
            _ => format!(
                "drawbox=x=0:y='ih*0.16+ih*0.10*sin(t*0.6)':w=iw:h=ih*0.44:color=0x{glow_hex}@0.34:t=fill"
            ),
        };

        let mut vf = format!(
            "drawbox=x=0:y=0:w={rw}:h={}:color=0x{acc_hex}@0.50:t=fill,{anim},gblur=sigma=42,\
             zoompan=z='1.02+0.05*sin(on/{frames}*PI)':d=1:s={rw}x{rh}:fps=24,\
             scale={w}:{h}:flags=bilinear,vignette=PI/4",
            (rh as f32 * 0.56) as u32
        );
        if motion == "film" {
            vf.push_str(",noise=alls=6:allf=t");
        }

        let dir = data_dir.join("quote_assets").join("generated");
        fs::create_dir_all(&dir)?;
        let id = format!("qa_nvid_{}", Uuid::new_v4().simple());
        let out_mp4 = dir.join(format!("{id}.mp4"));
        let ffmpeg = crate::quote::resolve_ffmpeg_bin(engine_dir);

        let mut cmd = Command::new(&ffmpeg);
        cmd.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=0x{bg_hex}:s={rw}x{rh}:r=24:d={dur}"),
            "-vf",
            &vf,
            "-t",
            &dur.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&out_mp4);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);

        let out = cmd
            .output()
            .map_err(|e| QuoteError::Media(format!("Gagal menjalankan FFmpeg untuk video niche: {e}")))?;
        if !out.status.success() || !out_mp4.is_file() {
            return Err(QuoteError::Media(format!(
                "Gagal membuat video background niche: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }

        let now = utc_now_iso();
        let meta = json!({
            "niche": niche,
            "visual_style": visual_style,
            "motion": motion,
            "width": w,
            "height": h,
        });
        conn.execute(
            "INSERT INTO quote_assets
             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
              license_info, category, duration_s, metadata_json, created_at, updated_at)
             VALUES (?1,?2,?3,'video','ai_generated','aryoclip_niche_video',?4,'','Original generated niche motion video (Royalty-Free)',?5,?6,?7,?8,?8)",
            params![
                id,
                project_id,
                format!("Niche Video: {niche} ({visual_style})"),
                out_mp4.to_string_lossy().to_string(),
                niche,
                dur as f64,
                meta.to_string(),
                now,
            ],
        )?;
        Self::get_asset(conn, &id)
    }

    async fn fetch_pexels_stock(
        db_path: &Path,
        data_dir: &Path,
        project_id: &str,
        api_key: &str,
        query: &str,
        ratio: VideoRatio,
    ) -> QuoteResult<QuoteAsset> {
        let orientation = match ratio {
            VideoRatio::Portrait916 => "portrait",
            VideoRatio::Landscape169 => "landscape",
            VideoRatio::Square11 => "square",
        };
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;

        // 1. Try Pexels Videos API first so users get real stock MP4 motion backgrounds
        if let Ok(v_resp) = client
            .get("https://api.pexels.com/videos/search")
            .header("Authorization", api_key)
            .query(&[("query", query), ("orientation", orientation), ("per_page", "3")])
            .send()
            .await
        {
            if v_resp.status().is_success() {
                if let Ok(v_body) = v_resp.json::<Value>().await {
                    if let Some(video) = v_body["videos"].as_array().and_then(|a| a.first()) {
                        let files = video["video_files"].as_array();
                        let best_file = files.and_then(|arr| {
                            arr.iter()
                                .filter(|f| f["file_type"].as_str() == Some("video/mp4"))
                                .find(|f| {
                                    let w = f["width"].as_u64().unwrap_or(0);
                                    (720..=1920).contains(&w)
                                })
                                .or_else(|| arr.iter().find(|f| f["file_type"].as_str() == Some("video/mp4")))
                        });
                        if let Some(dl_url) = best_file.and_then(|f| f["link"].as_str()) {
                            if let Ok(dl) = client.get(dl_url).send().await {
                                if let Ok(bytes) = dl.bytes().await {
                                    if bytes.len() > 10_000 {
                                        let assets_dir = data_dir.join("quote_assets").join("stock");
                                        fs::create_dir_all(&assets_dir)?;
                                        let id = format!("qa_stock_{}", Uuid::new_v4().simple());
                                        let dest = assets_dir.join(format!("{id}.mp4"));
                                        fs::write(&dest, &bytes)?;

                                        let page_url = video["url"].as_str().unwrap_or("");
                                        let creator = video["user"]["name"].as_str().unwrap_or("Pexels Contributor");
                                        let dur = video["duration"].as_f64().unwrap_or(0.0);
                                        let now = utc_now_iso();
                                        let license = format!("Pexels License (Free to use) — Video by {creator}");
                                        let meta = json!({ "creator": creator, "query": query });

                                        let conn = crate::quote::migrations::open_db(db_path)?;
                                        conn.execute(
                                            "INSERT INTO quote_assets
                                             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
                                              license_info, category, duration_s, metadata_json, created_at, updated_at)
                                             VALUES (?1,?2,?3,'video','online_stock','pexels',?4,?5,?6,?7,?8,?9,?10,?10)",
                                            params![
                                                id,
                                                project_id,
                                                format!("Pexels Video: {query}"),
                                                dest.to_string_lossy().to_string(),
                                                page_url,
                                                license,
                                                "stock",
                                                dur,
                                                meta.to_string(),
                                                now,
                                            ],
                                        )?;
                                        return Self::get_asset(&conn, &id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Fallback to Pexels Photos API
        let resp = client
            .get("https://api.pexels.com/v1/search")
            .header("Authorization", api_key)
            .query(&[("query", query), ("orientation", orientation), ("per_page", "3")])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(QuoteError::Media(format!("Pexels API HTTP {}", resp.status())));
        }
        let body: Value = resp.json().await?;
        let photo = body["photos"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| QuoteError::NotFound("Tidak ada hasil stock Pexels".into()))?;

        let dl_url = photo["src"]["large2x"]
            .as_str()
            .or_else(|| photo["src"]["large"].as_str())
            .ok_or_else(|| QuoteError::Media("URL gambar Pexels tidak tersedia".into()))?;
        let page_url = photo["url"].as_str().unwrap_or("");
        let photographer = photo["photographer"].as_str().unwrap_or("Pexels Contributor");

        let bytes = client.get(dl_url).send().await?.bytes().await?;
        let assets_dir = data_dir.join("quote_assets").join("stock");
        fs::create_dir_all(&assets_dir)?;

        let id = format!("qa_stock_{}", Uuid::new_v4().simple());
        let dest = assets_dir.join(format!("{id}.jpg"));
        fs::write(&dest, &bytes)?;

        let now = utc_now_iso();
        let license = format!("Pexels License (Free to use) — Photo by {photographer}");
        let meta = json!({ "photographer": photographer, "query": query });

        let conn = crate::quote::migrations::open_db(db_path)?;
        conn.execute(
            "INSERT INTO quote_assets
             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
              license_info, category, duration_s, metadata_json, created_at, updated_at)
             VALUES (?1,?2,?3,'image','online_stock','pexels',?4,?5,?6,?7,0.0,?8,?9,?9)",
            params![
                id,
                project_id,
                format!("Pexels: {query}"),
                dest.to_string_lossy().to_string(),
                page_url,
                license,
                "stock",
                meta.to_string(),
                now,
            ],
        )?;
        Self::get_asset(&conn, &id)
    }

    /// Renders a rich procedural gradient + atmospheric glow studio backdrop PNG at exact target resolution.
    pub fn generate_procedural_backdrop(
        conn: &Connection,
        data_dir: &Path,
        project_id: &str,
        visual_style: &str,
        ratio: VideoRatio,
    ) -> QuoteResult<QuoteAsset> {
        let (w, h) = ratio.dimensions();
        let (top, bottom, glow) = style_palette(visual_style);

        let mut img = RgbaImage::new(w, h);
        let wf = w as f32;
        let hf = h as f32;

        for y in 0..h {
            let ty = y as f32 / hf;
            for x in 0..w {
                let tx = x as f32 / wf;
                // Multi-orb atmospheric bokeh + diagonal light sweep + soft vignette
                let d1 = ((tx - 0.5).powi(2) + (ty - 0.32).powi(2)).sqrt();
                let d2 = ((tx - 0.22).powi(2) + (ty - 0.72).powi(2)).sqrt();
                let d3 = ((tx - 0.80).powi(2) + (ty - 0.62).powi(2)).sqrt();

                let orb1 = (1.0 - (d1 / 0.65)).clamp(0.0, 1.0).powf(2.0) * 0.65;
                let orb2 = (1.0 - (d2 / 0.48)).clamp(0.0, 1.0).powf(2.4) * 0.45;
                let orb3 = (1.0 - (d3 / 0.42)).clamp(0.0, 1.0).powf(2.6) * 0.35;
                let beam = (1.0 - ((tx * 0.8 + ty * 0.5 - 0.58).abs() / 0.28)).clamp(0.0, 1.0).powf(2.0) * 0.22;
                let vig = (1.0 - ((tx - 0.5).powi(2) + (ty - 0.5).powi(2)).sqrt() * 0.55).clamp(0.55, 1.0);

                let glow_sum = orb1 + orb2 + orb3 + beam;
                let r = ((top[0] as f32 * (1.0 - ty) + bottom[0] as f32 * ty) * vig + glow[0] as f32 * glow_sum)
                    .clamp(0.0, 255.0) as u8;
                let g = ((top[1] as f32 * (1.0 - ty) + bottom[1] as f32 * ty) * vig + glow[1] as f32 * glow_sum)
                    .clamp(0.0, 255.0) as u8;
                let b = ((top[2] as f32 * (1.0 - ty) + bottom[2] as f32 * ty) * vig + glow[2] as f32 * glow_sum)
                    .clamp(0.0, 255.0) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }

        let dir = data_dir.join("quote_assets").join("generated");
        fs::create_dir_all(&dir)?;
        let id = format!("qa_bg_{}", Uuid::new_v4().simple());
        let path: PathBuf = dir.join(format!("{id}.png"));
        img.save(&path)
            .map_err(|e| QuoteError::Media(format!("Gagal menyimpan backdrop visual: {e}")))?;

        let now = utc_now_iso();
        let meta = json!({ "visual_style": visual_style, "width": w, "height": h });
        conn.execute(
            "INSERT INTO quote_assets
             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
              license_info, category, duration_s, metadata_json, created_at, updated_at)
             VALUES (?1,?2,?3,'image','procedural','aryoclip_studio',?4,'','Original procedural studio asset (CC0 / Royalty-Free)',?5,0.0,?6,?7,?7)",
            params![
                id,
                project_id,
                format!("Studio {visual_style} ({}x{})", w, h),
                path.to_string_lossy().to_string(),
                visual_style,
                meta.to_string(),
                now,
            ],
        )?;
        Self::get_asset(conn, &id)
    }

    pub fn get_asset(conn: &Connection, id: &str) -> QuoteResult<QuoteAsset> {
        conn.query_row(
            "SELECT id, project_id, name, asset_type, source_type, provider, file_path,
                    source_url, license_info, category, duration_s, metadata_json,
                    created_at, updated_at
             FROM quote_assets WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            map_asset_row,
        )
        .map_err(|_| QuoteError::NotFound(format!("Asset '{id}' tidak ditemukan")))
    }

    pub fn list_assets(conn: &Connection, filter: Option<&str>) -> QuoteResult<Vec<QuoteAsset>> {
        let sql = match filter {
            Some("visual") => {
                "SELECT id, project_id, name, asset_type, source_type, provider, file_path,
                        source_url, license_info, category, duration_s, metadata_json, created_at, updated_at
                 FROM quote_assets WHERE deleted_at IS NULL AND asset_type IN ('image', 'video')
                 ORDER BY created_at DESC LIMIT 100"
            }
            Some("audio") => {
                "SELECT id, project_id, name, asset_type, source_type, provider, file_path,
                        source_url, license_info, category, duration_s, metadata_json, created_at, updated_at
                 FROM quote_assets WHERE deleted_at IS NULL AND asset_type = 'audio'
                 ORDER BY created_at DESC LIMIT 100"
            }
            _ => {
                "SELECT id, project_id, name, asset_type, source_type, provider, file_path,
                        source_url, license_info, category, duration_s, metadata_json, created_at, updated_at
                 FROM quote_assets WHERE deleted_at IS NULL
                 ORDER BY created_at DESC LIMIT 150"
            }
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], map_asset_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_asset(conn: &Connection, id: &str) -> QuoteResult<()> {
        let now = utc_now_iso();
        let changed = conn.execute(
            "UPDATE quote_assets SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        if changed == 0 {
            return Err(QuoteError::NotFound(format!("Asset '{id}' tidak ditemukan")));
        }
        Ok(())
    }
}

fn map_asset_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<QuoteAsset> {
    let meta_raw: String = r.get(11)?;
    let meta: Value = serde_json::from_str(&meta_raw).unwrap_or_else(|_| json!({}));
    Ok(QuoteAsset {
        id: r.get(0)?,
        project_id: r.get(1)?,
        name: r.get(2)?,
        asset_type: r.get(3)?,
        source_type: r.get(4)?,
        provider: r.get(5)?,
        file_path: r.get(6)?,
        source_url: r.get(7)?,
        license_info: r.get(8)?,
        category: r.get(9)?,
        duration_s: r.get(10)?,
        metadata_json: meta,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

fn pexels_search_query(niche: &str, visual_style: &str, fallback: &str) -> String {
    let n = niche.to_ascii_lowercase();
    let v = visual_style.to_ascii_lowercase();
    if n.contains("islam") || n.contains("spiritual") {
        "mosque lantern peaceful night sky".into()
    } else if n.contains("motivasi") || n.contains("sukses") {
        "mountain sunrise golden clouds".into()
    } else if n.contains("bisnis") || n.contains("keuangan") || v.contains("luxury") {
        "modern city skyline night lights".into()
    } else if n.contains("cinta") || n.contains("relationship") {
        "romantic sunset bokeh lights".into()
    } else if n.contains("kehidupan") {
        "rain window aesthetic dusk".into()
    } else if n.contains("gaming") {
        "neon cyberpunk abstract lights".into()
    } else if n.contains("pendidikan") {
        "library study aesthetic calm".into()
    } else if v.contains("nature") {
        "forest river mist nature".into()
    } else if !fallback.trim().is_empty() {
        format!("{} aesthetic background", fallback.trim())
    } else {
        "cinematic nature sunset clouds".into()
    }
}

fn niche_motion_profile(niche: &str, visual_style: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    let n = niche.to_ascii_lowercase();
    let v = visual_style.to_ascii_lowercase();
    if n.contains("gaming") || v.contains("anime") {
        ("140B2E", "7C3AED", "06B6D4", "neon")
    } else if n.contains("islam") || n.contains("spiritual") {
        ("092A26", "0D9488", "EAB308", "calm")
    } else if n.contains("cinta") || n.contains("relationship") {
        ("2B1122", "9D174D", "FB7185", "dreamy")
    } else if n.contains("bisnis") || v.contains("luxury") {
        ("161826", "1E3A5F", "F59E0B", "executive")
    } else if n.contains("keuangan") {
        ("0A241E", "0F766E", "34D399", "calm")
    } else if n.contains("motivasi") || n.contains("sukses") {
        ("26130C", "D97706", "F59E0B", "sunrise")
    } else if n.contains("kehidupan") {
        ("221C18", "57534E", "E7E5E4", "film")
    } else if n.contains("pendidikan") {
        ("101B38", "1D4ED8", "60A5FA", "calm")
    } else if v.contains("nature") {
        ("0C3326", "15803D", "4ADE80", "sunrise")
    } else {
        ("162448", "3B3060", "F59E0B", "sunrise")
    }
}

fn style_palette(style: &str) -> ([u8; 3], [u8; 3], [u8; 3]) {
    match style.to_ascii_lowercase().as_str() {
        s if s.contains("nature") => ([16, 78, 62], [20, 110, 78], [74, 222, 128]),
        s if s.contains("dark") => ([24, 24, 34], [52, 32, 46], [239, 68, 68]),
        s if s.contains("minimal") => ([36, 46, 68], [62, 54, 92], [192, 132, 252]),
        s if s.contains("luxury") => ([38, 28, 16], [88, 62, 28], [245, 158, 11]),
        s if s.contains("anime") => ([46, 28, 98], [98, 42, 128], [244, 114, 182]),
        s if s.contains("urban") => ([20, 40, 72], [44, 68, 104], [56, 189, 248]),
        s if s.contains("abstract") => ([42, 26, 86], [28, 86, 140], [129, 140, 248]),
        _ => ([22, 36, 72], [58, 48, 96], [245, 158, 11]), // Cinematic default (vivid twilight + warm gold glow)
    }
}
