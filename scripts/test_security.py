"""Automated security hardening tests untuk AryoClip (Phase 4)."""
import os
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "backend"))

_TMP = Path(tempfile.mkdtemp(prefix="aryoclip_sec_"))
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
os.environ["ARYOCLIP_DATA"] = str(_TMP)
os.environ["ARYOCLIP_OUTPUT"] = str(_TMP / "output")
os.environ["ARYOCLIP_TOKEN"] = "sec-test-token-123"

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
from logging_util import redact_secrets  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402


def test_secret_redaction():
    raw = "Authorization: Bearer super_secret_token_99999 and gsk_abcdef1234567890"
    red = redact_secrets(raw)
    assert "super_secret_token_99999" not in red
    assert "gsk_abcdef1234567890" not in red
    assert "[REDACTED]" in red
    print("[OK] redact_secrets")


def test_auth_and_json_size_limit():
    db.init()
    client = TestClient(server.app)
    r_no = client.get("/settings")
    assert r_no.status_code == 401
    r_bad = client.get("/settings", headers={"X-AryoClip-Token": "wrong"})
    assert r_bad.status_code == 401
    r_ok = client.get("/settings", headers={"X-AryoClip-Token": "sec-test-token-123"})
    assert r_ok.status_code == 200

    # JSON > 2MB ditolak (HTTP 413)
    big_body = '{"prompt":"' + ("a" * (2 * 1024 * 1024 + 100)) + '"}'
    r_big = client.post(
        "/sessions",
        content=big_body,
        headers={"X-AryoClip-Token": "sec-test-token-123", "Content-Type": "application/json"},
    )
    assert r_big.status_code == 413, r_big.status_code
    print("[OK] token check + JSON size limit (413)")


def test_custom_url_and_web_path_isolation():
    client = TestClient(server.app)
    hdr = {"X-AryoClip-Token": "sec-test-token-123"}

    # Tolak URL dengan kredensial inline
    r_cred = client.put("/settings", json={"custom_base_url": "http://user:pass@127.0.0.1:11434/v1"}, headers=hdr)
    assert r_cred.status_code == 400
    r_bad_scheme = client.put("/settings", json={"custom_base_url": "file:///etc/passwd"}, headers=hdr)
    assert r_bad_scheme.status_code == 400

    # Mode Web=True harus menolak file_path di luar DATA/uploads
    outside_file = _TMP / "outside.mp4"
    outside_file.write_bytes(b"dummy")
    with patch.object(config, "WEB", True):
        r_sess = client.post("/sessions", json={"file_path": str(outside_file)}, headers=hdr)
        assert r_sess.status_code == 403, r_sess.text
        r_wm = client.put("/settings/watermark-image", json={"path": str(outside_file)}, headers=hdr)
        assert r_wm.status_code == 403, r_wm.text
        r_bgm = client.put("/settings/bgm-audio", json={"path": str(outside_file)}, headers=hdr)
        assert r_bgm.status_code == 403, r_bgm.text
    print("[OK] custom_base_url validation + WEB=1 path isolation (403)")


if __name__ == "__main__":
    test_secret_redaction()
    test_auth_and_json_size_limit()
    test_custom_url_and_web_path_isolation()
    db.close_all()
    print("SEMUA TEST KEAMANAN PHASE 4 LULUS.")
