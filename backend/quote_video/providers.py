"""Provider abstractions (LLMProvider, TTSProvider, VisualProvider, RenderProvider) untuk AI Quote Video."""
from __future__ import annotations

from abc import ABC, abstractmethod
from pathlib import Path
from typing import Any


class LLMProvider(ABC):
    @abstractmethod
    def generate_quote(self, params: dict[str, Any]) -> list[dict[str, str]]:
        """Generate list of quote variations."""

    @abstractmethod
    def generate_script(self, params: dict[str, Any]) -> str:
        """Generate narration script from quote & duration."""

    @abstractmethod
    def generate_storyboard(self, params: dict[str, Any]) -> list[dict[str, Any]]:
        """Generate structured scene storyboard."""


class TTSProvider(ABC):
    @abstractmethod
    def generate_audio(self, text: str, out_dir: Path, language: str = "id", voice: str | None = None, speed: float = 1.0) -> Path:
        """Synthesize voice-over audio file."""

    @abstractmethod
    def list_voices(self) -> list[dict[str, str]]:
        """Return available TTS voices."""

    @abstractmethod
    def preview_voice(self, text: str, out_dir: Path, language: str = "id", voice: str | None = None, speed: float = 1.0) -> Path:
        """Generate short preview audio sample."""


class VisualProvider(ABC):
    @abstractmethod
    def search_assets(self, query: str, media_type: str = "image") -> list[dict[str, Any]]:
        """Search available assets in local library/stock."""

    @abstractmethod
    def generate_image(self, prompt: str, out_path: Path) -> Path:
        """Generate or render a visual background image."""

    @abstractmethod
    def get_asset_metadata(self, asset_id: str) -> dict[str, Any] | None:
        """Return metadata & license status for an asset."""


class RenderProvider(ABC):
    @abstractmethod
    def create_render_job(self, project_id: str) -> dict[str, Any]:
        """Enqueue persistent render job."""

    @abstractmethod
    def get_job_status(self, job_id: str) -> dict[str, Any] | None:
        """Return render job status & progress."""

    @abstractmethod
    def cancel_render_job(self, job_id: str) -> dict[str, Any]:
        """Cancel pending or processing render job."""
