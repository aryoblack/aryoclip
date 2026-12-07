"""Akses SQLite. Satu koneksi per thread, WAL mode, foreign keys ON."""
import json
import sqlite3
import threading
import uuid
from datetime import datetime, timezone

from config import DATA, DB_PATH, SCHEMA

_local = threading.local()
_conns_lock = threading.Lock()
_conns: list[sqlite3.Connection] = []


def now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def new_id() -> str:
    return str(uuid.uuid4())


def conn() -> sqlite3.Connection:
    c = getattr(_local, "conn", None)
    if c is None:
        DATA.mkdir(parents=True, exist_ok=True)
        c = sqlite3.connect(DB_PATH, timeout=30, check_same_thread=False)
        c.row_factory = sqlite3.Row
        c.execute("PRAGMA journal_mode = WAL")
        c.execute("PRAGMA busy_timeout = 5000")
        c.execute("PRAGMA foreign_keys = ON")
        _local.conn = c
        with _conns_lock:
            _conns.append(c)
    return c


def close():
    c = getattr(_local, "conn", None)
    if c is not None:
        _local.conn = None
        with _conns_lock:
            if c in _conns:
                _conns.remove(c)
        try:
            c.close()
        except sqlite3.Error:
            pass


def close_all():
    _local.conn = None
    with _conns_lock:
        items = list(_conns)
        _conns.clear()
    for c in items:
        try:
            c.close()
        except sqlite3.Error:
            pass


def init():
    c = conn()
    exists = c.execute("SELECT 1 FROM sqlite_master WHERE name='sessions'").fetchone()
    if not exists:
        c.executescript(SCHEMA.read_text(encoding="utf-8"))
    _migrate(c)
    c.executescript(SCHEMA.with_name("export_schema.sql").read_text(encoding="utf-8"))
    qschema = SCHEMA.parent / "quote_video" / "quote_schema.sql"
    if qschema.is_file():
        c.executescript(qschema.read_text(encoding="utf-8"))
    acschema = SCHEMA.parent / "autoclipper" / "autoclipper_schema.sql"
    if acschema.is_file():
        c.executescript(acschema.read_text(encoding="utf-8"))
    thschema = SCHEMA.parent / "thumbnail_schema.sql"
    if thschema.is_file():
        c.executescript(thschema.read_text(encoding="utf-8"))
    vsschema = SCHEMA.parent / "voice_studio_schema.sql"
    if vsschema.is_file():
        c.executescript(vsschema.read_text(encoding="utf-8"))
    # sesi yang terputus karena app ditutup paksa: tandai error, jangan menggantung
    c.execute(
        "UPDATE sessions SET stage='error', error='App ditutup saat proses berjalan', updated_at=? "
        "WHERE stage IN ('queued','fetch','transcribe','detect','render')",
        (now(),),
    )
    c.execute("UPDATE clips SET status='failed', error='App ditutup saat render' WHERE status IN ('tracking','rendering')")
    if vsschema.is_file():
        c.execute(
            "UPDATE voiceover_projects SET status='error', error='App ditutup saat proses berjalan', updated_at=? "
            "WHERE status IN ('analyzing','scripting','synthesizing','syncing','mixing','running')",
            (now(),),
        )
    c.commit()


def _migrate(c):
    """Tambah kolom baru ke DB versi lama (ALTER TABLE ADD COLUMN aman dijalankan ulang)."""
    scols = {r[1] for r in c.execute("PRAGMA table_info(sessions)")}
    if "opts" not in scols:
        c.execute("ALTER TABLE sessions ADD COLUMN opts TEXT NOT NULL DEFAULT '{}'")
    if "heatmap" not in scols:
        c.execute("ALTER TABLE sessions ADD COLUMN heatmap TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(heatmap))")
    cols = {r[1] for r in c.execute("PRAGMA table_info(clips)")}
    if "format_options" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN format_options TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(format_options))")
    if "title_overlay" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN title_overlay INTEGER NOT NULL DEFAULT 0 CHECK (title_overlay IN (0,1))")
    if "gaming_crop" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN gaming_crop TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(gaming_crop))")
    if "hook_clip_on" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN hook_clip_on INTEGER NOT NULL DEFAULT 0 CHECK (hook_clip_on IN (0,1))")
    if "peak_s" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN peak_s REAL")
    if "heat_score" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN heat_score INTEGER NOT NULL DEFAULT 0 CHECK (heat_score BETWEEN 0 AND 100)")
    if "segments" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN segments TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(segments))")
    if "social_caption" not in cols:
        c.execute("ALTER TABLE clips ADD COLUMN social_caption TEXT NOT NULL DEFAULT ''")
    sc_cols = {r[1] for r in c.execute("PRAGMA table_info(caption_styles)")}
    if "animation" not in sc_cols:
        c.execute("ALTER TABLE caption_styles ADD COLUMN animation TEXT NOT NULL DEFAULT 'none'")
    c.execute(
        """CREATE TABLE IF NOT EXISTS youtube_uploads (
          id             TEXT PRIMARY KEY,
          clip_id        TEXT REFERENCES clips(id) ON DELETE SET NULL,
          video_id       TEXT,
          url            TEXT,
          title          TEXT NOT NULL,
          privacy_status TEXT NOT NULL DEFAULT 'private',
          status         TEXT NOT NULL CHECK (status IN ('uploading','done','failed')),
          error          TEXT,
          account_id     TEXT,
          channel_id     TEXT,
          channel_title  TEXT,
          created_at     TEXT NOT NULL
        )"""
    )
    c.execute("CREATE INDEX IF NOT EXISTS yt_uploads_clip_idx ON youtube_uploads (clip_id, created_at DESC)")
    c.commit()
    _migrate_youtube_uploads_channel(c)
    _migrate_sessions_duration_check(c)
    _migrate_caption_styles_anim_check(c)


def _migrate_youtube_uploads_channel(c):
    cols = {r[1] for r in c.execute("PRAGMA table_info(youtube_uploads)").fetchall()}
    for col in ("account_id", "channel_id", "channel_title"):
        if col not in cols:
            c.execute(f"ALTER TABLE youtube_uploads ADD COLUMN {col} TEXT")
    c.commit()


def _migrate_sessions_duration_check(c):
    """Perluas CHECK constraint sessions.clip_duration pada DB lama agar mendukung '90' dan '60-90'."""
    row_ = c.execute("SELECT sql FROM sqlite_master WHERE type='table' AND name='sessions'").fetchone()
    if not row_ or not row_[0] or "'90'" in row_[0] or "clip_duration" not in row_[0]:
        return
    c.commit()
    c.execute("PRAGMA foreign_keys = OFF")
    try:
        c.execute("BEGIN")
        c.execute(
            """CREATE TABLE sessions_new (
              id            TEXT PRIMARY KEY,
              source_type   TEXT NOT NULL CHECK (source_type IN ('url','file')),
              source_url    TEXT,
              source_path   TEXT,
              title         TEXT,
              duration_s    REAL,
              width         INTEGER,
              height        INTEGER,
              fps           REAL,
              audio_track   INTEGER NOT NULL DEFAULT 0,
              language      TEXT,
              provider      TEXT NOT NULL,
              model         TEXT NOT NULL,
              transcribe_mode TEXT NOT NULL CHECK (transcribe_mode IN ('offline','online')),
              clip_count    INTEGER NOT NULL DEFAULT 5 CHECK (clip_count BETWEEN 1 AND 10),
              clip_duration TEXT NOT NULL DEFAULT '30-60' CHECK (clip_duration IN ('30','60','90','30-60','60-90')),
              stage         TEXT NOT NULL DEFAULT 'queued'
                CHECK (stage IN ('queued','fetch','transcribe','detect','render','done','error','cancelled')),
              error         TEXT,
              output_dir    TEXT NOT NULL,
              opts          TEXT NOT NULL DEFAULT '{}',
              heatmap       TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(heatmap)),
              created_at    TEXT NOT NULL,
              updated_at    TEXT NOT NULL,
              CHECK ((source_type = 'url' AND source_url IS NOT NULL) OR (source_type = 'file' AND source_path IS NOT NULL))
            )"""
        )
        old_cols = [r[1] for r in c.execute("PRAGMA table_info(sessions)")]
        col_list = ", ".join(old_cols)
        c.execute(f"INSERT INTO sessions_new ({col_list}) SELECT {col_list} FROM sessions")
        c.execute("DROP TABLE sessions")
        c.execute("ALTER TABLE sessions_new RENAME TO sessions")
        c.execute("CREATE INDEX IF NOT EXISTS sessions_created_idx ON sessions (created_at DESC)")
        c.execute("CREATE INDEX IF NOT EXISTS sessions_stage_idx ON sessions (stage)")
        c.commit()
    except Exception:
        c.rollback()
        raise
    finally:
        c.execute("PRAGMA foreign_keys = ON")


def _migrate_caption_styles_anim_check(c):
    """Perluas CHECK constraint caption_styles.animation pada DB lama agar mendukung 'karaoke'."""
    row_ = c.execute("SELECT sql FROM sqlite_master WHERE type='table' AND name='caption_styles'").fetchone()
    if not row_ or not row_[0] or "'karaoke'" in row_[0] or "animation" not in row_[0]:
        return
    c.commit()
    c.execute("PRAGMA foreign_keys = OFF")
    try:
        c.execute("BEGIN")
        c.execute(
            """CREATE TABLE caption_styles_new (
              id              TEXT PRIMARY KEY,
              name            TEXT NOT NULL UNIQUE,
              builtin         INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0,1)),
              font_family     TEXT NOT NULL,
              font_size       INTEGER NOT NULL CHECK (font_size BETWEEN 20 AND 200),
              color           TEXT NOT NULL,
              highlight_color TEXT NOT NULL,
              outline_color   TEXT NOT NULL DEFAULT '#000000',
              outline_px      INTEGER NOT NULL DEFAULT 4,
              bold            INTEGER NOT NULL DEFAULT 1 CHECK (bold IN (0,1)),
              uppercase       INTEGER NOT NULL DEFAULT 0 CHECK (uppercase IN (0,1)),
              box             INTEGER NOT NULL DEFAULT 0 CHECK (box IN (0,1)),
              words_per_line  INTEGER NOT NULL DEFAULT 0,
              position_y      REAL NOT NULL DEFAULT 0.70 CHECK (position_y BETWEEN 0 AND 1),
              animation       TEXT NOT NULL DEFAULT 'none' CHECK (animation IN ('none','pop','bounce','karaoke')),
              created_at      TEXT NOT NULL,
              updated_at      TEXT NOT NULL
            )"""
        )
        old_cols = [r[1] for r in c.execute("PRAGMA table_info(caption_styles)")]
        col_list = ", ".join(old_cols)
        c.execute(f"INSERT INTO caption_styles_new ({col_list}) SELECT {col_list} FROM caption_styles")
        c.execute("DROP TABLE caption_styles")
        c.execute("ALTER TABLE caption_styles_new RENAME TO caption_styles")
        c.commit()
    except Exception:
        c.rollback()
        raise
    finally:
        c.execute("PRAGMA foreign_keys = ON")


def row(r):
    return dict(r) if r is not None else None


def one(sql, args=()):
    return row(conn().execute(sql, args).fetchone())


def all_(sql, args=()):
    return [dict(r) for r in conn().execute(sql, args).fetchall()]


def exec_(sql, args=()):
    c = conn()
    c.execute(sql, args)
    c.commit()


def update(table: str, id_: str, fields: dict, key: str = "id", *, transaction=None):
    if not fields:
        return
    fields = {**fields}
    if table in ("sessions", "clips", "caption_styles"):
        fields["updated_at"] = now()
    cols = ", ".join(f"{k}=?" for k in fields)
    execute = exec_ if transaction is None else transaction.execute
    execute(f"UPDATE {table} SET {cols} WHERE {key}=?", (*fields.values(), id_))


# ---------- settings (key-value JSON) ----------

DEFAULT_SETTINGS = {
    "provider": "groq",
    "model": "openai/gpt-oss-120b",
    "transcribe_mode": "online",
    "output_dir": None,  # None = Videos\Klipku
    "clip_count": 5,
    "clip_duration": "30-60",
    "resolution": "1080p",
    "caption_style_id": "builtin-tegas-kuning",
    "whisper_model": "small",
    "watermark": {"mode": "off", "text": "", "position": "tr", "opacity": 0.85, "size": 0.18},
    "cookies_mode": "off",
    "cookies_browser": "firefox",
    "welcome_seen": False,
    "custom_base_url": "http://127.0.0.1:11434/v1",
    "video_encoder": "auto",
    "audio_normalize": True,
    "audio_denoise": False,
    "whisper_device": "auto",
    "bgm": {"enabled": False, "volume": 0.18, "ducking": True},
}


def get_settings() -> dict:
    out = dict(DEFAULT_SETTINGS)
    for r in all_("SELECT key, value FROM settings"):
        try:
            out[r["key"]] = json.loads(r["value"])
        except (ValueError, TypeError):
            continue
    return out


def set_setting(key: str, value):
    exec_(
        "INSERT INTO settings(key, value, updated_at) VALUES(?,?,?) "
        "ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        (key, json.dumps(value), now()),
    )
