"""Path dan konstanta bersama. Semua nilai datang dari env yang di-set Electron."""
import os
from pathlib import Path

EXE = ".exe" if os.name == "nt" else ""
ENGINE = Path(os.environ.get("ARYOCLIP_ENGINE") or os.environ.get("KLIPKU_ENGINE") or Path(__file__).resolve().parent.parent)
DATA = Path(os.environ.get("ARYOCLIP_DATA") or os.environ.get("KLIPKU_DATA") or (Path.home() / ".aryoclip"))
DEFAULT_OUTPUT = Path(os.environ.get("ARYOCLIP_OUTPUT") or os.environ.get("KLIPKU_OUTPUT") or (Path.home() / "Videos" / "AryoClip"))
TOKEN = os.environ.get("ARYOCLIP_TOKEN") or os.environ.get("KLIPKU_TOKEN", "")
WEB = (os.environ.get("ARYOCLIP_WEB") or os.environ.get("KLIPKU_WEB")) == "1"

BIN = ENGINE / "bin"
FFMPEG = BIN / f"ffmpeg{EXE}"
FFPROBE = BIN / f"ffprobe{EXE}"
DENO = BIN / f"deno{EXE}"
YUNET = ENGINE / "models" / "face_detection_yunet_2023mar.onnx"
FONTS = ENGINE / "fonts"
DB_PATH = (DATA / "klipku.db") if (DATA / "klipku.db").exists() and not (DATA / "aryoclip.db").exists() else (DATA / "aryoclip.db")
COOKIES_FILE = DATA / "cookies.txt"
SCHEMA = Path(__file__).resolve().parent / "schema.sql"

NO_WINDOW = 0x08000000 if os.name == "nt" else 0  # CREATE_NO_WINDOW

# yt-dlp mencari deno & ffmpeg di PATH: taruh folder bin app paling depan.
os.environ["PATH"] = str(BIN) + os.pathsep + os.environ.get("PATH", "")

# Provider AI: semuanya punya endpoint kompatibel OpenAI (chat completions).
PROVIDERS = {
    "groq": {
        "label": "Groq",
        "base": "https://api.groq.com/openai/v1",
        "models": ["openai/gpt-oss-120b", "llama-3.3-70b-versatile", "openai/gpt-oss-20b"],
        "key_url": "https://console.groq.com/keys",
    },
    "gemini": {
        "label": "Gemini",
        "base": "https://generativelanguage.googleapis.com/v1beta/openai",
        "models": ["gemini-2.5-flash", "gemini-2.5-flash-lite", "gemini-2.5-pro", "gemini-2.0-flash"],
        "key_url": "https://aistudio.google.com/apikey",
    },
    "openrouter": {
        "label": "OpenRouter",
        "base": "https://openrouter.ai/api/v1",
        "models": ["openrouter/free"],
        "key_url": "https://openrouter.ai/keys",
    },
    "openai": {
        "label": "OpenAI",
        "base": "https://api.openai.com/v1",
        "models": ["gpt-4o-mini", "gpt-4o", "gpt-4.1-mini"],
        "key_url": "https://platform.openai.com/api-keys",
    },
    "custom": {
        "label": "Lokal / Custom (Ollama, LM Studio)",
        "base": "http://127.0.0.1:11434/v1",
        "models": ["llama3.1:8b", "qwen2.5:14b", "gemma3:12b"],
        "key_url": "https://ollama.com",
        "key_optional": True,
    },
}
GROQ_STT_MODEL = "whisper-large-v3-turbo"
GITHUB_REPO = "aryoblack/aryoclip"
SHELL_VERSION = (os.environ.get("ARYOCLIP_SHELL_VERSION") or os.environ.get("KLIPKU_SHELL_VERSION") or "").strip()
