"""API key disimpan di Keychain (macOS) / Credential Manager (Windows) via keyring,
tidak pernah di DB atau file teks."""
import os

import keyring

from config import WEB

SERVICE = "AryoClip"
LEGACY_SERVICE = "Klipku"
_web_keys = {}


def get(provider: str):
    if WEB:
        p = provider.upper()
        return (
            _web_keys.get(provider)
            or os.environ.get(f"ARYOCLIP_{p}_API_KEY")
            or os.environ.get(f"KLIPKU_{p}_API_KEY")
        )
    try:
        val = keyring.get_password(SERVICE, provider)
        if val:
            return val
        return keyring.get_password(LEGACY_SERVICE, provider)
    except Exception:  # noqa: BLE001
        return None


def set_(provider: str, key: str):
    key = (key or "").strip()
    if WEB:
        if key:
            _web_keys[provider] = key
        else:
            _web_keys.pop(provider, None)
        return
    if key:
        keyring.set_password(SERVICE, provider, key)
    else:
        for svc in (SERVICE, LEGACY_SERVICE):
            try:
                keyring.delete_password(svc, provider)
            except Exception:  # noqa: BLE001
                pass


def status(providers) -> dict:
    return {p: bool(get(p)) for p in providers}
