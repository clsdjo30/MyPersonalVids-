"""Schéma d'entrée validé et construction de la sortie normalisée."""

from __future__ import annotations

from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field, field_validator

Task = Literal[
    "image_generation", "image_edit", "background_removal", "upscale",
    "text_to_speech", "voice_clone", "lip_sync", "talking_avatar",
    "image_to_video", "text_to_video", "transcription",
]

MAX_TEXT = 20_000
MAX_PROMPT = 8_000


class OutputTarget(BaseModel):
    model_config = ConfigDict(extra="ignore")
    key: str = Field(min_length=1, max_length=512)
    put_url: str = Field(min_length=8, max_length=8192)
    mime: str = Field(min_length=3, max_length=100)

    @field_validator("put_url")
    @classmethod
    def http_only(cls, v: str) -> str:
        if not v.startswith(("https://", "http://")):
            raise ValueError("put_url doit être une URL http(s)")
        return v


class ModelRef(BaseModel):
    model_config = ConfigDict(extra="ignore")
    slug: str = ""
    version: str = ""
    params: dict[str, Any] | None = None


class JobInput(BaseModel):
    """Entrée d'un job. Les champs inconnus sont ignorés (compatibilité ascendante)."""

    model_config = ConfigDict(extra="ignore")
    task: Task
    job_id: str = ""
    attempt: int = Field(default=1, ge=1, le=100)
    model: ModelRef = Field(default_factory=ModelRef)
    prompt: str | None = Field(default=None, max_length=MAX_PROMPT)
    negative_prompt: str | None = Field(default=None, max_length=MAX_PROMPT)
    text: str | None = Field(default=None, max_length=MAX_TEXT)
    language: str | None = Field(default=None, max_length=16)
    voice_id: str | None = Field(default=None, max_length=256)
    speed: float | None = Field(default=None, ge=0.5, le=2.0)
    emotion: str | None = Field(default=None, max_length=64)
    width: int | None = Field(default=None, ge=64, le=4096)
    height: int | None = Field(default=None, ge=64, le=4096)
    aspect: str | None = Field(default=None, max_length=16)
    duration_s: float | None = Field(default=None, gt=0, le=600)
    seed: int | None = None
    scale: int | None = Field(default=None, ge=1, le=8)
    image_url: str | None = None
    audio_url: str | None = None
    video_url: str | None = None
    reference_urls: list[str] = Field(default_factory=list, max_length=8)
    extra: dict[str, Any] = Field(default_factory=dict)
    outputs: list[OutputTarget] = Field(default_factory=list, max_length=8)

    def param(self, name: str, default: Any = None) -> Any:
        """Paramètre d'exécution : requête (`extra`) puis valeurs par défaut du modèle."""
        if name in self.extra and self.extra[name] is not None:
            return self.extra[name]
        if self.model.params and self.model.params.get(name) is not None:
            return self.model.params[name]
        return default

    def size(self, default: tuple[int, int] = (1024, 1024)) -> tuple[int, int]:
        if self.width and self.height:
            return self.width, self.height
        return {
            "9:16": (768, 1344), "16:9": (1344, 768), "1:1": (1024, 1024),
            "4:5": (896, 1120), "3:4": (896, 1184),
        }.get(self.aspect or "", default)


class Result:
    """Sortie en construction ; `to_dict()` produit le JSON attendu par le studio."""

    def __init__(self) -> None:
        self.artifacts: list[dict[str, str]] = []
        self.text: str | None = None
        self.json: Any = None
        self.segments: list[dict[str, Any]] = []
        self.meta: dict[str, Any] = {}

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {"artifacts": self.artifacts, "meta": self.meta}
        if self.text is not None:
            out["text"] = self.text
        if self.json is not None:
            out["json"] = self.json
        if self.segments:
            out["segments"] = self.segments
        return out
