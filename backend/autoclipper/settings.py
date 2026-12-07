"""Settings khusus modul AI Auto Clipper (disimpan non-destruktif di tabel `settings`)."""
from __future__ import annotations

import json
from typing import Any

import db

_SETTINGS_KEY = "autoclipper_config"

DEFAULT_AC_SETTINGS: dict[str, Any] = {
    "default_template_id": "ac-tpl-podcast",
    "whisper_engine": "offline",  # offline | groq | openai
    "auto_edit_on_run": True,
    "auto_qc_on_run": True,
    "default_rpm_usd": 0.15,
    "scheduler_enabled": True,
}


def get_ac_settings() -> dict[str, Any]:
    row = db.one("SELECT value FROM settings WHERE key=?", (_SETTINGS_KEY,))
    saved: dict[str, Any] = {}
    if row and row.get("value"):
        try:
            saved = json.loads(row["value"])
        except json.JSONDecodeError:
            saved = {}
    return {**DEFAULT_AC_SETTINGS, **(saved if isinstance(saved, dict) else {})}


def update_ac_settings(patch: dict[str, Any]) -> dict[str, Any]:
    cur = get_ac_settings()
    if "default_template_id" in patch and patch["default_template_id"]:
        cur["default_template_id"] = str(patch["default_template_id"]).strip()
    if "whisper_engine" in patch and patch["whisper_engine"] in ("offline", "groq", "openai"):
        cur["whisper_engine"] = patch["whisper_engine"]
    for bkey in ("auto_edit_on_run", "auto_qc_on_run", "scheduler_enabled"):
        if bkey in patch and patch[bkey] is not None:
            cur[bkey] = bool(patch[bkey])
    if "default_rpm_usd" in patch and patch["default_rpm_usd"] is not None:
        cur["default_rpm_usd"] = max(0.0, min(100.0, float(patch["default_rpm_usd"])))

    db.exec_(
        """INSERT INTO settings (key, value, updated_at) VALUES (?,?,?)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at""",
        (_SETTINGS_KEY, json.dumps(cur), db.now()),
    )
    return cur
