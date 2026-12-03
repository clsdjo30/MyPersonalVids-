"""Backend factice (``STUDIO_WORKER_FAKE=1``) : sorties minimales mais valides, sans GPU ni
poids de modèle. Sert aux tests du contrat et aux essais d'intégration à coût nul."""

from __future__ import annotations

import io
import struct
import wave
import zlib
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .contract import JobInput
    from .runtime import Inputs, Produced, Progress

FAMILY_TASKS = {
    "image": {"image_generation", "image_edit"},
    "matting": {"background_removal", "upscale"},
    "voice": {"text_to_speech", "voice_clone"},
    "video": {"image_to_video", "text_to_video"},
    "lipsync": {"lip_sync", "talking_avatar"},
    "transcribe": {"transcription"},
}


def png(w: int = 8, h: int = 8, rgb: tuple[int, int, int] = (90, 60, 200)) -> bytes:
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t: bytes, d: bytes) -> bytes:
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def wav(seconds: float = 0.5, rate: int = 16000) -> bytes:
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"\x00\x00" * int(seconds * rate))
    return buf.getvalue()


class FakeFamily:
    def __init__(self, name: str) -> None:
        self.name = name
        self.TASKS = frozenset(FAMILY_TASKS[name])

    def infer(self, job: "JobInput", inputs: "Inputs", work: Path, progress: "Progress") -> "Produced":
        from .runtime import JobError, Produced

        progress(50)
        meta = {"simulated": True, "family": self.name}
        if job.task in ("image_generation", "image_edit", "background_removal", "upscale"):
            if job.task != "image_generation" and inputs.image is None:
                raise JobError("image d'entrée requise (invalid)")
            f = work / "out.png"
            f.write_bytes(png())
            return Produced(file=f, mime="image/png", meta=meta)
        if job.task == "text_to_speech":
            if not job.text:
                raise JobError("texte requis (invalid)")
            f = work / "out.wav"
            f.write_bytes(wav())
            return Produced(file=f, mime="audio/wav", meta={**meta, "characters": len(job.text)})
        if job.task == "voice_clone":
            if inputs.audio is None:
                raise JobError("échantillon audio requis (invalid)")
            return Produced(json={"voice_id": f"zs:{job.job_id}"}, meta=meta)
        if job.task == "transcription":
            src = inputs.audio or inputs.video
            if src is None:
                raise JobError("média à transcrire requis (invalid)")
            seg = [{"start": 0.0, "end": 1.2, "text": "Bonjour et bienvenue."}]
            return Produced(text="Bonjour et bienvenue.", segments=seg, meta={**meta, "language": job.language or "fr"})
        # Vidéo : en-tête MP4 minimal (ftyp) — suffisant pour le contrat, pas pour la lecture.
        f = work / "out.mp4"
        f.write_bytes(struct.pack(">I", 24) + b"ftypisom" + b"\x00\x00\x02\x00isomiso2")
        return Produced(file=f, mime="video/mp4", meta={**meta, "duration_s": job.duration_s or 5})
