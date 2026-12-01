"""Transcription horodatée : faster-whisper large-v3 (MIT)."""

from __future__ import annotations

import os
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress
from ._media import duration, to_wav16k

TASKS = frozenset({"transcription"})
MODEL = os.environ.get("WHISPER_MODEL", "large-v3")
_model = None


def warmup() -> None:
    global _model
    from faster_whisper import WhisperModel

    _model = WhisperModel(MODEL, device="cuda", compute_type="float16")


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    src = inputs.audio or inputs.video
    if src is None:
        raise JobError("média à transcrire requis (invalid)")
    if _model is None:
        warmup()
    audio = to_wav16k(src, work / "in.wav")
    total = max(duration(audio), 0.1)
    segs, info = _model.transcribe(str(audio), language=job.language or None, vad_filter=True, word_timestamps=False)
    out = []
    for s in segs:
        out.append({"start": round(s.start, 3), "end": round(s.end, 3), "text": s.text.strip()})
        progress(10 + int(85 * min(s.end / total, 1)))
    return Produced(text=" ".join(x["text"] for x in out), segments=out,
                    meta={"language": info.language, "language_probability": round(info.language_probability, 3), "output_seconds": total, "model_id": MODEL})
