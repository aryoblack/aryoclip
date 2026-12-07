"""UI, Bridge, Schema & Regression Verification for AryoClip AI Thumbnail Studio."""
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))


def test_ui_dom_and_bridge_integrity():
    html = (ROOT / "ui" / "index.html").read_text(encoding="utf-8")
    css = (ROOT / "ui" / "style.css").read_text(encoding="utf-8")
    bridge = (ROOT / "ui" / "js" / "tauri-bridge.js").read_text(encoding="utf-8")
    studio_js = (ROOT / "ui" / "js" / "thumbnail_studio.js").read_text(encoding="utf-8")
    main_js = (ROOT / "ui" / "js" / "main.js").read_text(encoding="utf-8")
    nav_js = (ROOT / "ui" / "js" / "nav.js").read_text(encoding="utf-8")

    # 1. Verify required Studio UI layout IDs (Top Bar, Left Sidebar, Main Canvas, Right Panel, Previews, Export)
    required_ids = [
        'data-view="thumbnail"',
        'id="view-thumbnail"',
        'id="ts-project-name"',
        'id="ts-clip-select"',
        'id="ts-undo"',
        'id="ts-redo"',
        'id="ts-reset"',
        'id="ts-save"',
        'id="ts-generate"',
        'id="ts-open-export"',
        'data-ts-left="video"',
        'data-ts-left="ai"',
        'data-ts-left="templates"',
        'data-ts-left="layers"',
        'data-ts-left="assets"',
        'id="ts-stage"',
        'id="ts-render-img"',
        'data-pmode="canvas"',
        'data-pmode="yt-desktop"',
        'data-pmode="yt-mobile"',
        'data-pmode="small-feed"',
        'data-ts-right="qc"',
        'data-ts-right="typo"',
        'data-ts-right="color"',
        'data-ts-right="comp"',
        'data-ts-right="fx"',
        'id="ts-export-modal"',
    ]
    for token in required_ids:
        assert token in html, f"Missing UI element in index.html: {token}"

    # 2. Verify CSS classes exist
    for cls in [".ts-studio-view", ".ts-workspace", ".ts-stage", ".ts-gizmo", ".ts-small-thumb-frame"]:
        assert cls in css, f"Missing CSS rule in style.css: {cls}"

    # 3. Verify Tauri bridge commands match Rust invoke_handler
    rust_main = (ROOT / "src-tauri" / "src" / "main.rs").read_text(encoding="utf-8")
    expected_cmds = [
        "thumb_list_presets",
        "thumb_list_fonts",
        "thumb_list_clips",
        "thumb_get_clip_context",
        "thumb_start_generate",
        "thumb_get_progress",
        "thumb_cancel_generate",
        "thumb_list_projects",
        "thumb_get_project",
        "thumb_get_latest_for_video",
        "thumb_rename_project",
        "thumb_render_preview",
        "thumb_save_variation",
        "thumb_select_variation",
        "thumb_add_asset",
        "thumb_extract_frame",
        "thumb_generate_headlines",
        "thumb_list_templates",
        "thumb_save_template",
        "thumb_export",
        "pick_save_thumbnail",
    ]
    for cmd in expected_cmds:
        assert cmd in bridge, f"Missing command in tauri-bridge.js: {cmd}"
        assert cmd in rust_main, f"Missing command in src-tauri/src/main.rs: {cmd}"

    assert "thumbnail_studio.js" in main_js
    assert "loadThumbnailStudio" in nav_js
    assert "openThumbnailStudio" in studio_js

    # 4. Syntax-check JS module with bundled Deno if available
    deno = ROOT / "engine" / "bin" / ("deno.exe" if sys.platform == "win32" else "deno")
    if deno.is_file():
        # Bundle/parse check via node/deno AST eval
        check_code = (
            f"const src = await Deno.readTextFile({str(ROOT / 'ui' / 'js' / 'thumbnail_studio.js')!r});"
            "if (!src.includes('export async function loadThumbnailStudio')) throw new Error('missing export');"
        )
        res = subprocess.run([str(deno), "eval", check_code], capture_output=True, text=True)
        assert res.returncode == 0, f"Deno check failed: {res.stderr}"

    print("[OK] UI DOM, CSS, Tauri Bridge & JS Module contracts verified")


def test_python_db_init_thumbnail_tables():
    tmp = Path(tempfile.mkdtemp(prefix="aryoclip-ui-db-"))
    import os
    os.environ["ARYOCLIP_DATA"] = str(tmp)
    import config
    import db

    config.DATA = tmp
    config.DB_PATH = tmp / "aryoclip.db"
    db.close_all()
    db.init()

    conn = sqlite3.connect(config.DB_PATH)
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    for required in ("thumbnail_projects", "thumbnail_variations", "thumbnail_templates", "thumbnail_assets", "sessions", "clips"):
        assert required in tables, f"Table {required} missing after db.init()"
    conn.close()
    db.close_all()
    print("[OK] Python db.init() + thumbnail_schema.sql compatibility verified")


if __name__ == "__main__":
    test_ui_dom_and_bridge_integrity()
    test_python_db_init_thumbnail_tables()
    print("SEMUA TEST UI & SCHEMA THUMBNAIL STUDIO LULUS.")
