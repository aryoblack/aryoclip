# Database Design — AI Quote Video Generator

Semua tabel baru ditambahkan menggunakan `CREATE TABLE IF NOT EXISTS` di `backend/quote_video/quote_schema.sql` dan diinisialisasi melalui `db.py` tanpa mengubah atau menghapus tabel existing (`sessions`, `clips`, `caption_styles`, `settings`).

## Entitas Baru

1. **`niches`**:
   - `id` (TEXT PK), `name` (TEXT NOT NULL), `slug` (TEXT UNIQUE NOT NULL), `description` (TEXT), `language` (TEXT DEFAULT `'id'`), `tone` (TEXT DEFAULT `'inspirational'`), `writing_instructions` (TEXT), `default_template_id` (TEXT), `default_visual_style` (TEXT), `is_builtin` (INTEGER 0/1), `is_active` (INTEGER 0/1), `created_at`, `updated_at`.
2. **`video_templates`**:
   - `id` (TEXT PK), `name` (TEXT NOT NULL), `slug` (TEXT UNIQUE NOT NULL), `description` (TEXT), `is_builtin` (INTEGER 0/1), `config_json` (TEXT CHECK `json_valid(config_json)`), `created_at`, `updated_at`.
3. **`quote_projects`**:
   - `id` (TEXT PK), `title` (TEXT NOT NULL), `niche_id` (TEXT REFERENCES `niches(id)` ON DELETE SET NULL), `topic` (TEXT), `language` (TEXT DEFAULT `'id'`), `tone` (TEXT), `target_audience` (TEXT), `duration_s` (INTEGER CHECK IN (15,30,45,60)), `resolution` (TEXT DEFAULT `'1080x1920'`), `template_id` (TEXT REFERENCES `video_templates(id)` ON DELETE SET NULL), `selected_quote` (TEXT), `selected_hook` (TEXT), `supporting_message` (TEXT), `closing_statement` (TEXT), `script_text` (TEXT), `voice_config` (TEXT CHECK `json_valid`), `subtitle_config` (TEXT CHECK `json_valid`), `visual_config` (TEXT CHECK `json_valid`), `audio_path` (TEXT), `status` (TEXT DEFAULT `'draft'`), `created_at`, `updated_at`.
4. **`quote_variations`**:
   - `id` (TEXT PK), `project_id` (TEXT NOT NULL REFERENCES `quote_projects(id)` ON DELETE CASCADE), `quote_text`, `hook`, `supporting_message`, `closing_statement`, `suggested_title`, `is_selected` (INTEGER 0/1), `created_at`.
5. **`quote_scenes`**:
   - `id` (TEXT PK), `project_id` (TEXT NOT NULL REFERENCES `quote_projects(id)` ON DELETE CASCADE), `scene_number` (INTEGER), `duration_s` (REAL), `hook`, `quote_text`, `narration`, `subtitle`, `suggested_visual`, `text_animation`, `transition`, `created_at`.
6. **`media_assets`**:
   - `id` (TEXT PK), `name` (TEXT NOT NULL), `media_type` (TEXT CHECK IN (`'image'`,`'video'`,`'audio'`)), `file_path` (TEXT NOT NULL), `source_type` (TEXT CHECK IN (`'upload'`,`'ai_generated'`,`'stock'`,`'builtin'`)), `provider` (TEXT), `license_status` (TEXT CHECK IN (`'verified'`,`'unverified'`,`'cc_by'`)), `attribution` (TEXT), `metadata_json` (TEXT CHECK `json_valid`), `created_at`.
7. **`project_assets`**:
   - `id` (TEXT PK), `project_id` (TEXT NOT NULL REFERENCES `quote_projects(id)` ON DELETE CASCADE), `asset_id` (TEXT NOT NULL REFERENCES `media_assets(id)` ON DELETE CASCADE), `role` (TEXT CHECK IN (`'background'`,`'music'`,`'overlay'`)), `crop_json` (TEXT CHECK `json_valid`), `created_at`.
8. **`render_jobs`**:
   - `id` (TEXT PK), `project_id` (TEXT NOT NULL REFERENCES `quote_projects(id)` ON DELETE CASCADE), `status` (TEXT CHECK IN (`'pending'`,`'processing'`,`'completed'`,`'failed'`,`'cancelled'`)), `progress` (REAL DEFAULT 0), `current_step` (TEXT), `error` (TEXT), `started_at`, `completed_at`, `created_at`.
9. **`render_outputs`**:
   - `id` (TEXT PK), `project_id` (TEXT NOT NULL REFERENCES `quote_projects(id)` ON DELETE CASCADE), `job_id` (TEXT REFERENCES `render_jobs(id)` ON DELETE SET NULL), `file_path` (TEXT NOT NULL), `resolution` (TEXT), `duration_s` (REAL), `size_bytes` (INTEGER), `created_at`.

## Migrasi & Integritas
- Seluruh foreign key menggunakan `ON DELETE CASCADE` atau `ON DELETE SET NULL`.
- Indeks dibuat pada `quote_variations(project_id)`, `quote_scenes(project_id, scene_number)`, `render_jobs(project_id, status)`, dan `render_outputs(project_id)`.
- Saat startup backend, job `render_jobs` berstatus `'processing'` atau `'pending'` yang terputus akibat restart ditandai `'failed'` dengan pesan aman (atau dapat di-retry).
