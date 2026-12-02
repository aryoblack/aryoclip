"""Structured logging dan utilitas redaksi rahasia (API key / token) untuk AryoClip."""
import logging
import re
import sys

_SECRET_PATTERNS = (
    re.compile(r"(Bearer\s+)[A-Za-z0-9._\-]{8,}", re.IGNORECASE),
    re.compile(r"\b(gsk_|AIza|sk-or-|sk-proj-|sk-)[A-Za-z0-9._\-]{8,}"),
)


def redact_secrets(text: str) -> str:
    """Samarkan API key atau token Bearer sebelum ditulis ke log atau dikembalikan ke klien."""
    if not text:
        return ""
    out = str(text)
    for pat in _SECRET_PATTERNS:
        out = pat.sub(r"\1[REDACTED]", out)
    return out


def get_logger(name: str = "aryoclip") -> logging.Logger:
    logger = logging.getLogger(name)
    if not logger.handlers:
        handler = logging.StreamHandler(sys.stderr)
        handler.setFormatter(logging.Formatter("%(asctime)s [%(levelname)s] %(name)s: %(message)s", "%H:%M:%S"))
        logger.addHandler(handler)
        logger.setLevel(logging.INFO)
    return logger
