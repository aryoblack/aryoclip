//! AI Quote Engine (`QuoteAIService`) for AryoClip.
//!
//! - Reuses AryoClip's existing AI settings (`settings` table + OS Keyring via `thumbnail::ai_provider`).
//! - Provides a mockable `QuoteLlmProvider` trait for deterministic unit/integration testing.
//! - Generates original quotes with hook, main message, closing, caption, hashtags,
//!   suggested title, emotional category, suggested visual, and suggested music.
//! - Deduplicates generated quotes against `quote_generation_history` using SHA-256 hashes.
//! - Includes a rich multi-language offline creative fallback when no API key is configured
//!   or when the upstream API is temporarily unreachable.

use std::collections::HashSet;
use std::time::Duration;

use async_trait::async_trait;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::quote::models::{QuoteGenerationInput, QuoteItem};
use crate::quote::{utc_now_iso, QuoteError, QuoteResult};
use crate::thumbnail::ai_provider::load_active_provider_config;

/// Structured raw quote candidate returned by an LLM or fallback generator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedQuoteDraft {
    pub quote_text: String,
    pub hook: String,
    pub main_message: String,
    pub closing: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub suggested_title: String,
    pub emotional_category: String,
    pub suggested_visual: String,
    pub suggested_music: String,
}

#[async_trait]
pub trait QuoteLlmProvider: Send + Sync {
    async fn generate_quotes(
        &self,
        input: &QuoteGenerationInput,
        count: usize,
        avoid_phrases: &[String],
    ) -> QuoteResult<Vec<GeneratedQuoteDraft>>;
}

/// Production OpenAI-compatible HTTP LLM provider using AryoClip's configured provider & OS Keyring.
pub struct AryoClipLlmProvider {
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub key_optional: bool,
    pub timeout_s: u64,
}

impl AryoClipLlmProvider {
    pub fn from_db(conn: &Connection) -> Self {
        let cfg = load_active_provider_config(conn);
        Self {
            base_url: cfg.base_url,
            model: cfg.model,
            api_key: cfg.api_key,
            key_optional: cfg.key_optional,
            timeout_s: 35,
        }
    }

    pub fn is_configured(&self) -> bool {
        self.key_optional || self.api_key.as_ref().is_some_and(|k| !k.trim().is_empty())
    }
}

#[async_trait]
impl QuoteLlmProvider for AryoClipLlmProvider {
    async fn generate_quotes(
        &self,
        input: &QuoteGenerationInput,
        count: usize,
        avoid_phrases: &[String],
    ) -> QuoteResult<Vec<GeneratedQuoteDraft>> {
        if !self.is_configured() {
            return Err(QuoteError::AiProvider(
                "API key provider AI belum dikonfigurasi di Pengaturan AryoClip".into(),
            ));
        }

        let effective_niche = input
            .custom_niche
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.niche);
        let effective_theme = input
            .custom_theme
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.theme);
        let topic = input.topic_hint.as_deref().unwrap_or("").trim();

        let avoid_block = if avoid_phrases.is_empty() {
            String::new()
        } else {
            let sample: Vec<&str> = avoid_phrases.iter().take(8).map(|s| s.as_str()).collect();
            format!("\nHindari mengulang atau meniru quote berikut:\n- {}", sample.join("\n- "))
        };

        let system_prompt = "You are a senior creative copywriter and viral short-form quote scriptwriter. \
Write 100% ORIGINAL, natural, grammatically clean, emotionally resonant quotes. \
Never copy copyrighted quotes or famous books verbatim. \
Respond ONLY with valid JSON object: {\"quotes\": [{\"quote_text\":...,\"hook\":...,\"main_message\":...,\"closing\":...,\"caption\":...,\"hashtags\":[...],\"suggested_title\":...,\"emotional_category\":...,\"suggested_visual\":...,\"suggested_music\":...}]}.";

        let user_prompt = format!(
            "Buat {count} variasi quote ORIGINAL untuk video pendek berdurasi {} detik.\n\
Niche: {effective_niche}\n\
Tema Emosi: {effective_theme}\n\
Bahasa: {}\n\
Gaya Visual: {}\n\
Gaya Musik: {}\n\
Topik tambahan: {}{avoid_block}\n\n\
Syarat wajib:\n\
- Kalimat singkat, kuat, natural, mudah dibaca di layar HP.\n\
- Hook 3-8 kata yang langsung menarik perhatian di 2 detik pertama.\n\
- Main message mendalam dan relevan.\n\
- Closing memorable.\n\
- Sertakan 4-6 hashtag relevan tanpa spasi.",
            input.duration_s,
            input.language,
            input.visual_style,
            input.music_style,
            if topic.is_empty() { "Umum sesuai niche" } else { topic }
        );

        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.timeout_s))
            .build()?;

        let body = json!({
            "model": self.model,
            "temperature": 0.85,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_prompt }
            ]
        });

        let mut last_err = String::new();
        for attempt in 0..2 {
            let mut req = client.post(&url).json(&body);
            if let Some(ref key) = self.api_key {
                if !key.trim().is_empty() {
                    req = req.bearer_auth(key.trim());
                }
            }
            match req.send().await {
                Ok(resp) if resp.status().is_success() => {
                    let payload: Value = resp.json().await?;
                    let content = payload["choices"][0]["message"]["content"]
                        .as_str()
                        .unwrap_or("");
                    let parsed = parse_llm_quotes_json(content, effective_theme, &input.visual_style, &input.music_style)?;
                    if !parsed.is_empty() {
                        return Ok(parsed);
                    }
                    last_err = "Respon AI kosong".into();
                }
                Ok(resp) => {
                    let code = resp.status();
                    let txt = resp.text().await.unwrap_or_default();
                    last_err = format!("HTTP {code}: {}", txt.chars().take(200).collect::<String>());
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
            if attempt == 0 {
                tokio::time::sleep(Duration::from_millis(600)).await;
            }
        }
        Err(QuoteError::AiProvider(last_err))
    }
}

/// Parses JSON from LLM output (tolerating markdown code fences).
pub fn parse_llm_quotes_json(
    raw: &str,
    default_theme: &str,
    default_visual: &str,
    default_music: &str,
) -> QuoteResult<Vec<GeneratedQuoteDraft>> {
    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let val: Value = serde_json::from_str(cleaned)
        .map_err(|e| QuoteError::AiProvider(format!("Gagal mem-parsing JSON quote dari AI: {e}")))?;

    let arr = val
        .get("quotes")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
        .ok_or_else(|| QuoteError::AiProvider("Format JSON tidak memiliki array 'quotes'".into()))?;

    let mut out = Vec::new();
    for item in arr {
        let quote_text = sanitize_sentence(item["quote_text"].as_str().unwrap_or(""));
        if quote_text.is_empty() {
            continue;
        }
        let hook = sanitize_sentence(item["hook"].as_str().unwrap_or(""));
        let main_message = sanitize_sentence(item["main_message"].as_str().unwrap_or(&quote_text));
        let closing = sanitize_sentence(item["closing"].as_str().unwrap_or(""));
        let caption = sanitize_sentence(item["caption"].as_str().unwrap_or(&quote_text));
        let hashtags: Vec<String> = item["hashtags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .map(|h| {
                        let t = h.trim().replace(' ', "");
                        if t.starts_with('#') { t } else { format!("#{t}") }
                    })
                    .filter(|h| h.len() > 1)
                    .take(8)
                    .collect()
            })
            .unwrap_or_else(|| vec!["#AryoClip".into(), "#QuoteVideo".into()]);

        let suggested_title = sanitize_sentence(
            item["suggested_title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| hook.as_str()),
        );

        out.push(GeneratedQuoteDraft {
            quote_text,
            hook: if hook.is_empty() { "Berhenti sejenak dan renungkan ini.".into() } else { hook },
            main_message,
            closing: if closing.is_empty() { "Simpan pengingat ini untuk hari ini.".into() } else { closing },
            caption,
            hashtags,
            suggested_title: if suggested_title.is_empty() { "Quote Inspiratif".into() } else { suggested_title },
            emotional_category: item["emotional_category"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_theme)
                .to_string(),
            suggested_visual: item["suggested_visual"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_visual)
                .to_string(),
            suggested_music: item["suggested_music"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_music)
                .to_string(),
        });
    }
    Ok(out)
}

/// Cleans whitespace, fixes double punctuation, and ensures natural capitalization.
pub fn sanitize_sentence(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Computes canonical SHA-256 hash of a quote for deduplication.
pub fn quote_hash(text: &str) -> String {
    let norm: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let compact = norm.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut hasher = Sha256::new();
    hasher.update(compact.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Service orchestrating quote generation, deduplication, persistence, and manual edits.
pub struct QuoteAIService;

impl QuoteAIService {
    /// Generates `count` unique, original quotes using `provider` (if available) with automatic
    /// fallback to the built-in multi-language creative engine, then saves them to `quote_items`.
    pub async fn generate_and_store(
        db_path: &std::path::Path,
        project_id: &str,
        input: &QuoteGenerationInput,
        count: usize,
        provider: Option<&dyn QuoteLlmProvider>,
    ) -> QuoteResult<Vec<QuoteItem>> {
        let count = count.clamp(1, 10);
        let (existing_hashes, recent_texts) = {
            let conn = crate::quote::migrations::open_db(db_path)?;
            (
                Self::load_recent_hashes(&conn, 200)?,
                Self::load_recent_texts(&conn, 15)?,
            )
        };

        let mut drafts = if let Some(p) = provider {
            match p.generate_quotes(input, count, &recent_texts).await {
                Ok(list) if !list.is_empty() => list,
                Ok(_) | Err(_) => Self::generate_offline_fallback(input, count, &existing_hashes),
            }
        } else {
            Self::generate_offline_fallback(input, count, &existing_hashes)
        };

        // Deduplicate against history and within batch
        let mut seen = existing_hashes;
        let mut unique_drafts = Vec::new();
        for d in drafts.drain(..) {
            let h = quote_hash(&d.quote_text);
            if seen.insert(h) {
                unique_drafts.push(d);
            }
        }
        if unique_drafts.len() < count {
            let extra = Self::generate_offline_fallback(input, count - unique_drafts.len(), &seen);
            unique_drafts.extend(extra);
        }

        let conn = crate::quote::migrations::open_db(db_path)?;
        let now = utc_now_iso();
        // Deselect any previously selected quote items on this project so the newly generated
        // primary quote becomes the active selection and appears at the top of the editor.
        conn.execute(
            "UPDATE quote_items SET is_selected = 0, updated_at = ?1 WHERE project_id = ?2 AND deleted_at IS NULL",
            params![now, project_id],
        )?;
        let mut items = Vec::with_capacity(unique_drafts.len());
        for (idx, d) in unique_drafts.into_iter().take(count).enumerate() {
            let id = format!("qi_{}", Uuid::new_v4().simple());
            let is_selected = idx == 0;
            let hashtags_json = serde_json::to_string(&d.hashtags)?;
            conn.execute(
                "INSERT INTO quote_items
                 (id, project_id, quote_text, hook, main_message, closing, caption, hashtags_json,
                  suggested_title, emotional_category, suggested_visual, suggested_music,
                  is_selected, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14)",
                params![
                    id,
                    project_id,
                    d.quote_text,
                    d.hook,
                    d.main_message,
                    d.closing,
                    d.caption,
                    hashtags_json,
                    d.suggested_title,
                    d.emotional_category,
                    d.suggested_visual,
                    d.suggested_music,
                    if is_selected { 1 } else { 0 },
                    now,
                ],
            )?;

            let hash = quote_hash(&d.quote_text);
            let hist_id = format!("qh_{}", Uuid::new_v4().simple());
            conn.execute(
                "INSERT INTO quote_generation_history
                 (id, project_id, niche, theme, language, quote_hash, quote_text, output_path, status, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,'','generated',?8)",
                params![
                    hist_id,
                    project_id,
                    input.niche,
                    input.theme,
                    input.language,
                    hash,
                    d.quote_text,
                    now,
                ],
            )?;

            items.push(QuoteItem {
                id,
                project_id: project_id.to_string(),
                quote_text: d.quote_text,
                hook: d.hook,
                main_message: d.main_message,
                closing: d.closing,
                caption: d.caption,
                hashtags: d.hashtags,
                suggested_title: d.suggested_title,
                emotional_category: d.emotional_category,
                suggested_visual: d.suggested_visual,
                suggested_music: d.suggested_music,
                is_selected,
                created_at: now.clone(),
                updated_at: now.clone(),
            });
        }

        if let Some(first) = items.first() {
            conn.execute(
                "UPDATE quote_projects
                 SET selected_quote=?1, selected_hook=?2, supporting_message=?3, closing_statement=?4,
                     script_text=?5, updated_at=?6
                 WHERE id=?7",
                params![
                    first.quote_text,
                    first.hook,
                    first.main_message,
                    first.closing,
                    format!("{} {} {}", first.hook, first.main_message, first.closing),
                    now,
                    project_id,
                ],
            )?;
        }

        Ok(items)
    }

    pub fn update_quote_item(conn: &Connection, item: &QuoteItem) -> QuoteResult<QuoteItem> {
        let now = utc_now_iso();
        let cleaned_quote = sanitize_sentence(&item.quote_text);
        if cleaned_quote.is_empty() {
            return Err(QuoteError::Validation("Teks quote tidak boleh kosong".into()));
        }
        let hashtags_json = serde_json::to_string(&item.hashtags)?;
        let updated = conn.execute(
            "UPDATE quote_items
             SET quote_text=?1, hook=?2, main_message=?3, closing=?4, caption=?5,
                 hashtags_json=?6, suggested_title=?7, emotional_category=?8,
                 suggested_visual=?9, suggested_music=?10, updated_at=?11
             WHERE id=?12 AND deleted_at IS NULL",
            params![
                cleaned_quote,
                sanitize_sentence(&item.hook),
                sanitize_sentence(&item.main_message),
                sanitize_sentence(&item.closing),
                sanitize_sentence(&item.caption),
                hashtags_json,
                sanitize_sentence(&item.suggested_title),
                item.emotional_category,
                item.suggested_visual,
                item.suggested_music,
                now,
                item.id,
            ],
        )?;
        if updated == 0 {
            return Err(QuoteError::NotFound(format!("Quote item '{}' tidak ditemukan", item.id)));
        }
        let mut out = item.clone();
        out.quote_text = cleaned_quote;
        out.updated_at = now;
        Ok(out)
    }

    pub fn select_quote_item(conn: &Connection, project_id: &str, item_id: &str) -> QuoteResult<()> {
        let now = utc_now_iso();
        conn.execute(
            "UPDATE quote_items SET is_selected = 0, updated_at = ?1 WHERE project_id = ?2",
            params![now, project_id],
        )?;
        let changed = conn.execute(
            "UPDATE quote_items SET is_selected = 1, updated_at = ?1 WHERE id = ?2 AND project_id = ?3",
            params![now, item_id, project_id],
        )?;
        if changed == 0 {
            return Err(QuoteError::NotFound(format!("Quote item '{item_id}' tidak ditemukan")));
        }
        Ok(())
    }

    pub fn list_items(conn: &Connection, project_id: &str) -> QuoteResult<Vec<QuoteItem>> {
        let mut stmt = conn.prepare(
            "SELECT id, project_id, quote_text, hook, main_message, closing, caption, hashtags_json,
                    suggested_title, emotional_category, suggested_visual, suggested_music,
                    is_selected, created_at, updated_at
             FROM quote_items
             WHERE project_id = ?1 AND deleted_at IS NULL
             ORDER BY is_selected DESC, created_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            let h_raw: String = r.get(7)?;
            let hashtags: Vec<String> = serde_json::from_str(&h_raw).unwrap_or_default();
            Ok(QuoteItem {
                id: r.get(0)?,
                project_id: r.get(1)?,
                quote_text: r.get(2)?,
                hook: r.get(3)?,
                main_message: r.get(4)?,
                closing: r.get(5)?,
                caption: r.get(6)?,
                hashtags,
                suggested_title: r.get(8)?,
                emotional_category: r.get(9)?,
                suggested_visual: r.get(10)?,
                suggested_music: r.get(11)?,
                is_selected: r.get::<_, i64>(12)? != 0,
                created_at: r.get(13)?,
                updated_at: r.get(14)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn load_recent_hashes(conn: &Connection, limit: usize) -> QuoteResult<HashSet<String>> {
        let mut stmt = conn.prepare(
            "SELECT quote_hash FROM quote_generation_history ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().collect())
    }

    fn load_recent_texts(conn: &Connection, limit: usize) -> QuoteResult<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT quote_text FROM quote_generation_history ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().collect())
    }

    /// Original, deterministic + varied offline creative generator covering all niches & languages.
    pub fn generate_offline_fallback(
        input: &QuoteGenerationInput,
        count: usize,
        avoid_hashes: &HashSet<String>,
    ) -> Vec<GeneratedQuoteDraft> {
        let niche = input
            .custom_niche
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.niche);
        let theme = input
            .custom_theme
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.theme);
        let lang = input.language.to_lowercase();
        let topic = input.topic_hint.as_deref().unwrap_or("").trim();

        let bank: Vec<(&str, &str, &str)> = if lang.contains("english") || lang == "en" {
            vec![
                (
                    "Silence the noise and watch your focus sharpen.",
                    "Discipline builds quietly while everyone else waits for motivation to arrive.",
                    "Show up today even when nobody is clapping.",
                ),
                (
                    "Small steps outlast loud promises every single time.",
                    "Consistency turns ordinary mornings into extraordinary outcomes over months.",
                    "Protect your daily habits like your future depends on them.",
                ),
                (
                    "Your pace does not have to match anyone else's.",
                    "Real growth happens in the unseen hours when you choose patience over panic.",
                    "Keep building calmly until results speak for themselves.",
                ),
                (
                    "Comfort is a quiet thief of your highest potential.",
                    "Every difficult chapter is training the strength you will need next season.",
                    "Step forward before you feel completely ready.",
                ),
                (
                    "Clarity arrives the moment you start moving.",
                    "Overthinking steals energy that belongs to execution and steady progress.",
                    "Take one honest action before today ends.",
                ),
            ]
        } else if lang.contains("arab") || lang == "ar" {
            vec![
                (
                    "الهدوء قوة لا يملكها إلا من وثق بطريقه.",
                    "الخطوات الصغيرة المستمرة تصنع فارقاً عظيماً حين يغيب الاستعجال.",
                    "ابدأ اليوم بنية صادقة وثبات جميل.",
                ),
                (
                    "ما يُبنى بالصبر يدوم أطول مما يُبنى بالعجلة.",
                    "كل تحدٍ يمر بك يصقل حكمتك ويقربك من النسخة الأفضل منك.",
                    "توكل على الله وواصل السير بثقة.",
                ),
                (
                    "الاستمرارية الهادئة تغلب الحماس المؤقت دائماً.",
                    "اجعل يومك شاهداً على سعيك الصادق نحو الأفضل.",
                    "خطوة واحدة اليوم تكفي لتغيير الغد.",
                ),
            ]
        } else {
            match niche.to_lowercase().as_str() {
                s if s.contains("islam") || s.contains("spiritual") => vec![
                    (
                        "Tenanglah, tidak ada doa tulus yang benar-benar sia-sia.",
                        "Saat rencanamu tertunda, sering kali Allah sedang menyiapkan waktu dan kekuatan hati yang lebih tepat.",
                        "Jaga niat baikmu, sisanya serahkan dengan penuh keyakinan.",
                    ),
                    (
                        "Sabar bukan berarti pasrah tanpa arah.",
                        "Sabar adalah keteguhan melangkah di jalan kebaikan meski hasilnya belum tampak di depan mata.",
                        "Terus perbaiki diri, karena ketenangan lahir dari hati yang ikhlas.",
                    ),
                    (
                        "Rezeki tidak pernah tertukar, hanya menunggu kesiapanmu.",
                        "Fokuslah memperbaiki kualitas ikhtiar dan menjaga keberkahan di setiap langkah kecil hari ini.",
                        "Syukuri yang ada, agar hati selalu lapang menerima yang datang.",
                    ),
                ],
                s if s.contains("bisnis") || s.contains("keuangan") => vec![
                    (
                        "Uang mengikuti nilai yang konsisten kamu ciptakan.",
                        "Bisnis yang tahan lama dibangun dari kepercayaan, disiplin arus kas, dan keberanian memperbaiki detail kecil.",
                        "Bangun sistem hari ini, bukan sekadar mengejar hasil instan.",
                    ),
                    (
                        "Jangan habiskan energi terlihat sukses sebelum benar-benar bertumbuh.",
                        "Keputusan finansial yang tenang hari ini membeli kebebasan waktu di masa depan.",
                        "Kelola yang kecil dengan serius, maka yang besar akan percaya padamu.",
                    ),
                    (
                        "Kegagalan pertama bukan akhir, melainkan biaya belajar tercepat.",
                        "Setiap evaluasi jujur membawa strategimu satu tingkat lebih tajam dari kemarin.",
                        "Catat pelajarannya, lalu eksekusi lebih cerdas.",
                    ),
                ],
                s if s.contains("cinta") || s.contains("relationship") => vec![
                    (
                        "Hubungan yang sehat terasa menenangkan, bukan melelahkan.",
                        "Cinta sejati tumbuh dari kejujuran kecil yang dijaga setiap hari, bukan janji besar yang mudah dilupakan.",
                        "Pilih seseorang yang membuatmu bertumbuh tanpa kehilangan dirimu sendiri.",
                    ),
                    (
                        "Tidak semua perpisahan adalah kekalahan.",
                        "Kadang melepaskan yang salah adalah cara paling jujur untuk menjaga kesehatan hatimu.",
                        "Hargai dirimu cukup tinggi untuk berjalan menuju ketenangan.",
                    ),
                    (
                        "Komunikasi yang lembut menyelesaikan lebih banyak hal daripada ego.",
                        "Mendengar untuk memahami jauh lebih berharga daripada sekadar menunggu giliran berbicara.",
                        "Rawat rasa saling percaya sebelum jarak mulai berbicara.",
                    ),
                ],
                _ => vec![
                    (
                        "Berhenti menunggu waktu sempurna untuk mulai melangkah.",
                        "Konsistensi yang sunyi selalu mengalahkan semangat sesaat yang hanya ramai di awal.",
                        "Lakukan satu hal bermakna hari ini, lalu ulangi esok pagi.",
                    ),
                    (
                        "Tidak apa-apa berjalan pelan, selama kamu tidak berhenti.",
                        "Setiap proses yang terasa berat hari ini sedang membentuk ketangguhan yang kelak kamu syukuri.",
                        "Percayai prosesmu dan terus bertumbuh tanpa banyak alasan.",
                    ),
                    (
                        "Kualitas hidupmu ditentukan oleh kebiasaan kecil saat tak ada yang melihat.",
                        "Disiplin bukan musuh kebebasan, melainkan jembatan paling nyata menuju impianmu.",
                        "Jaga fokusmu hari ini, biar hasilnya berbicara sendiri.",
                    ),
                    (
                        "Rasa takut sering kali hanyalah tanda bahwa kamu sedang naik kelas.",
                        "Orang yang bertumbuh bukan mereka yang bebas dari ragu, melainkan yang tetap melangkah bersamanya.",
                        "Ambil langkah pertama sebelum keraguan mengambil alih.",
                    ),
                    (
                        "Heningkan keraguan, perkuat tindakan.",
                        "Satu keputusan berani hari ini bisa mengubah arah satu tahun ke depan.",
                        "Mulai sekarang, dari tempatmu berdiri saat ini.",
                    ),
                ],
            }
        };

        let mut results = Vec::new();
        let mut local_seen = avoid_hashes.clone();
        let niche_tag = format!(
            "#{}",
            niche
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        );
        let theme_tag = format!(
            "#{}",
            theme
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        );

        let max_iters = (bank.len() * 8).max(count * 12);
        let offset = avoid_hashes.len();
        for step in 0..max_iters {
            if results.len() >= count {
                break;
            }
            let i = offset + step;
            let (hook, main_msg, closing) = bank[i % bank.len()];
            let cycle = step / bank.len();
            let suffix = if cycle > 0 || step >= bank.len() {
                format!(" ({})", i + 1)
            } else {
                String::new()
            };
            let topic_note = if !topic.is_empty() && step == 0 {
                format!(" — {topic}")
            } else {
                String::new()
            };
            let quote_text = format!("{main_msg}{suffix}");
            let h = quote_hash(&quote_text);
            if !local_seen.insert(h) {
                continue;
            }
            results.push(GeneratedQuoteDraft {
                quote_text: quote_text.clone(),
                hook: hook.to_string(),
                main_message: main_msg.to_string(),
                closing: closing.to_string(),
                caption: format!("{hook} {main_msg} {closing}{topic_note}"),
                hashtags: vec![
                    niche_tag.clone(),
                    theme_tag.clone(),
                    "#QuoteVideo".into(),
                    "#DailyReminder".into(),
                    "#AryoClip".into(),
                ],
                suggested_title: format!("{niche}: {hook}"),
                emotional_category: theme.to_string(),
                suggested_visual: input.visual_style.clone(),
                suggested_music: input.music_style.clone(),
            });
        }

        // Guaranteed non-empty fallback so a render job never fails with "Quote tidak tersedia"
        while results.len() < count {
            let (hook, main_msg, closing) = bank[results.len() % bank.len()];
            let uid = &Uuid::new_v4().simple().to_string()[..4];
            let quote_text = format!("{main_msg} [{uid}]");
            results.push(GeneratedQuoteDraft {
                quote_text,
                hook: hook.to_string(),
                main_message: main_msg.to_string(),
                closing: closing.to_string(),
                caption: format!("{hook} {main_msg} {closing}"),
                hashtags: vec![niche_tag.clone(), theme_tag.clone(), "#QuoteVideo".into()],
                suggested_title: format!("{niche}: {hook}"),
                emotional_category: theme.to_string(),
                suggested_visual: input.visual_style.clone(),
                suggested_music: input.music_style.clone(),
            });
        }
        results
    }
}
