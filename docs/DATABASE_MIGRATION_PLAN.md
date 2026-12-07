# Database Migration Plan — AryoClip AI Auto Clipper

Dokumen ini merancang migrasi SQLite non-destruktif berdasarkan audit terhadap `backend/schema.sql`, `backend/export_schema.sql`, `backend/quote_video/quote_schema.sql`, dan `backend/db.py`.

---

## 1. Tabel Existing yang Dipertahankan (Jangan Dihapus/Diubah Destruktif)

- `sessions`, `transcripts`, `caption_styles`, `clips`, `crop_tracks`, `settings`, `youtube_uploads` (`schema.sql`)
- `export_revisions`, `export_jobs` (`export_schema.sql`)
- `niches`, `video_templates`, `quote_projects`, `quote_variations`, `quote_scenes`, `media_assets`, `project_assets`, `render_jobs`, `render_outputs` (`quote_schema.sql`)

> **Catatan:** `youtube_uploads` tetap dipertahankan agar fitur upload YouTube existing tetap bekerja penuh. Tabel publishing baru akan melengkapi multi-platform tanpa menghapus `youtube_uploads`.

---

## 2. Tabel Baru yang Akan Ditambahkan (`backend/autoclipper/autoclipper_schema.sql`)

Semua tabel menggunakan `CREATE TABLE IF NOT EXISTS` dan dijalankan secara idempoten di `db.init()` setelah migrasi existing:

1. **`campaigns`** — `id, name, description, status, schedule_cron, target_platforms_json, output_limit, created_at, updated_at`
2. **`campaign_rules`** — `id, campaign_id (FK), min_duration_s, max_duration_s, required_hashtags_json, required_mentions_json, editing_rules_json, qc_strict, updated_at`
3. **`campaign_sources`** — `id, campaign_id (FK), source_type, source_uri, session_id (nullable FK), license_verified, status, last_checked_at, created_at`
4. **`ai_analyses`** — `id, session_id (FK), campaign_id (nullable FK), provider, model, summary, topics_json, status, created_at`
5. **`ai_segments`** — `id, analysis_id (FK), start_s, end_s, topic, hook_text, storytelling_role, context_note, transcript_excerpt, interesting_score`
6. **`clip_candidates`** — `id, analysis_id (FK), campaign_id (nullable FK), clip_id (nullable FK), start_s, end_s, is_duplicate, rank_order, status, created_at`
7. **`ai_scoring`** — `id, candidate_id (FK), hook_score, context_score, flow_score, value_score, total_score, rationale`
8. **`clip_metadata`** — `id, clip_id (nullable FK), candidate_id (nullable FK), title, caption, hashtags_json, description, cta, thumbnail_text, created_at, updated_at`
9. **`clip_templates`** — `id, name, slug (UNIQUE), aspect_ratio, preset_config_json, is_builtin, created_at, updated_at`
10. **`publishing_accounts`** — `id, platform ('youtube'|'tiktok'|'instagram'), account_label, external_account_id, keyring_ref, scopes, status, expires_at, created_at, updated_at` *(Catatan: token OAuth disimpan di `keyring` via `keys.py`, hanya referensi `keyring_ref` yang disimpan di SQLite)*
11. **`publishing_jobs`** — `id, clip_id (nullable FK), account_id (FK), platform, scheduled_at, status, attempts, max_attempts, idempotency_key (UNIQUE), payload_json, last_error, created_at, updated_at`
12. **`publishing_logs`** — `id, job_id (FK), level, message, response_code, created_at`
13. **`clip_analytics`** — `id, publishing_job_id (nullable FK), platform, external_video_id, views, likes, comments, shares, estimated_revenue, fetched_at`
14. **`ai_usage_logs`** — `id, provider, model, operation, prompt_tokens, completion_tokens, total_tokens, estimated_cost_usd, session_id, created_at`
15. **`autoclipper_jobs`** — `id, job_type, campaign_id, session_id, source_id, clip_id, status, progress, current_step, attempts, max_attempts, idempotency_key (UNIQUE), payload_json, result_json, last_error, created_at, updated_at`
16. **`earnings_entries`** — `id, campaign_id, clip_id, platform, source_type, amount_usd, note, earned_at, created_at`

---

## 3. Strategi Keamanan & Resume Antrean

1. **Idempoten:** `db.init()` mengeksekusi schema baru dengan `CREATE TABLE IF NOT EXISTS` dan `CREATE INDEX IF NOT EXISTS`.
2. **Recovery saat Restart:** Job antrean baru (di tabel `publishing_jobs` / `autoclipper_jobs`) menggunakan status persisten (`pending`, `running`, `retry_wait`, `completed`, `failed`, `cancelled`) dan `idempotency_key` sehingga dapat dilanjutkan setelah aplikasi restart tanpa duplikasi.
3. **Kerahasiaan Token:** Tidak ada API key maupun OAuth access/refresh token yang disimpan plaintext di SQLite.
