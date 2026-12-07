//! Reusable Template System (`QuoteTemplateService`) for AryoClip Quote Video Generator.
//!
//! Supports 8 built-in studio templates plus full create, edit, duplicate, and soft-delete
//! operations for user custom templates.

use rusqlite::{params, Connection};
use serde_json::Value;
use uuid::Uuid;

use crate::quote::models::QuoteTemplate;
use crate::quote::{utc_now_iso, QuoteError, QuoteResult};

pub struct QuoteTemplateService;

impl QuoteTemplateService {
    pub fn list(conn: &Connection, category: Option<&str>) -> QuoteResult<Vec<QuoteTemplate>> {
        let sql = if category.is_some_and(|c| !c.trim().is_empty()) {
            "SELECT id, name, category, background_style, font, text_animation, transition,
                    music_style, subtitle_style, color_palette, video_ratio, is_builtin,
                    created_at, updated_at
             FROM quote_templates
             WHERE deleted_at IS NULL AND LOWER(category) = LOWER(?1)
             ORDER BY is_builtin DESC, name ASC"
        } else {
            "SELECT id, name, category, background_style, font, text_animation, transition,
                    music_style, subtitle_style, color_palette, video_ratio, is_builtin,
                    created_at, updated_at
             FROM quote_templates
             WHERE deleted_at IS NULL
             ORDER BY is_builtin DESC, name ASC"
        };

        let mut stmt = conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<QuoteTemplate> {
            let pal_raw: String = r.get(9)?;
            let palette: Value = serde_json::from_str(&pal_raw).unwrap_or_else(|_| serde_json::json!({}));
            Ok(QuoteTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                background_style: r.get(3)?,
                font: r.get(4)?,
                text_animation: r.get(5)?,
                transition: r.get(6)?,
                music_style: r.get(7)?,
                subtitle_style: r.get(8)?,
                color_palette: palette,
                video_ratio: r.get(10)?,
                is_builtin: r.get::<_, i64>(11)? != 0,
                created_at: r.get(12)?,
                updated_at: r.get(13)?,
            })
        };

        let mut out = Vec::new();
        if let Some(cat) = category.filter(|c| !c.trim().is_empty()) {
            for r in stmt.query_map(params![cat.trim()], map_row)? {
                out.push(r?);
            }
        } else {
            for r in stmt.query_map([], map_row)? {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn get(conn: &Connection, id: &str) -> QuoteResult<QuoteTemplate> {
        conn.query_row(
            "SELECT id, name, category, background_style, font, text_animation, transition,
                    music_style, subtitle_style, color_palette, video_ratio, is_builtin,
                    created_at, updated_at
             FROM quote_templates WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            |r| {
                let pal_raw: String = r.get(9)?;
                let palette: Value = serde_json::from_str(&pal_raw).unwrap_or_else(|_| serde_json::json!({}));
                Ok(QuoteTemplate {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    category: r.get(2)?,
                    background_style: r.get(3)?,
                    font: r.get(4)?,
                    text_animation: r.get(5)?,
                    transition: r.get(6)?,
                    music_style: r.get(7)?,
                    subtitle_style: r.get(8)?,
                    color_palette: palette,
                    video_ratio: r.get(10)?,
                    is_builtin: r.get::<_, i64>(11)? != 0,
                    created_at: r.get(12)?,
                    updated_at: r.get(13)?,
                })
            },
        )
        .map_err(|_| QuoteError::NotFound(format!("Template '{id}' tidak ditemukan")))
    }

    pub fn create(conn: &Connection, tpl: &QuoteTemplate) -> QuoteResult<QuoteTemplate> {
        let name = tpl.name.trim();
        if name.is_empty() {
            return Err(QuoteError::Validation("Nama template tidak boleh kosong".into()));
        }
        let now = utc_now_iso();
        let id = format!("tpl_custom_{}", Uuid::new_v4().simple());
        let pal_json = serde_json::to_string(&tpl.color_palette)?;
        conn.execute(
            "INSERT INTO quote_templates
             (id, name, category, background_style, font, text_animation, transition, music_style,
              subtitle_style, color_palette, video_ratio, is_builtin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0,?12,?12)",
            params![
                id,
                name,
                tpl.category,
                tpl.background_style,
                tpl.font,
                tpl.text_animation,
                tpl.transition,
                tpl.music_style,
                tpl.subtitle_style,
                pal_json,
                tpl.video_ratio,
                now,
            ],
        )?;
        Self::get(conn, &id)
    }

    pub fn update(conn: &Connection, tpl: &QuoteTemplate) -> QuoteResult<QuoteTemplate> {
        let existing = Self::get(conn, &tpl.id)?;
        if existing.is_builtin {
            return Err(QuoteError::Validation(
                "Template bawaan tidak bisa diedit langsung; gunakan Duplikasi untuk membuat versi kustom".into(),
            ));
        }
        let now = utc_now_iso();
        let pal_json = serde_json::to_string(&tpl.color_palette)?;
        conn.execute(
            "UPDATE quote_templates
             SET name=?1, category=?2, background_style=?3, font=?4, text_animation=?5,
                 transition=?6, music_style=?7, subtitle_style=?8, color_palette=?9,
                 video_ratio=?10, updated_at=?11
             WHERE id=?12 AND deleted_at IS NULL",
            params![
                tpl.name.trim(),
                tpl.category,
                tpl.background_style,
                tpl.font,
                tpl.text_animation,
                tpl.transition,
                tpl.music_style,
                tpl.subtitle_style,
                pal_json,
                tpl.video_ratio,
                now,
                tpl.id,
            ],
        )?;
        Self::get(conn, &tpl.id)
    }

    pub fn duplicate(conn: &Connection, id: &str, new_name: Option<&str>) -> QuoteResult<QuoteTemplate> {
        let mut copy = Self::get(conn, id)?;
        copy.name = new_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{} (Copy)", copy.name));
        copy.is_builtin = false;
        Self::create(conn, &copy)
    }

    pub fn delete(conn: &Connection, id: &str) -> QuoteResult<()> {
        let existing = Self::get(conn, id)?;
        if existing.is_builtin {
            return Err(QuoteError::Validation("Template bawaan tidak dapat dihapus".into()));
        }
        let now = utc_now_iso();
        conn.execute(
            "UPDATE quote_templates SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }
}
