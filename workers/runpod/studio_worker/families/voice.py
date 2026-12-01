"""Synthèse vocale et clonage « zero-shot » : F5-TTS (code MIT, poids CC-BY-NC — usage non
commercial, signalé dans le catalogue). Le worker est sans état : l'échantillon consenti est
fourni par le studio à chaque synthèse (`audio_url`)."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress
from ._media import duration, to_wav16k

TASKS = frozenset({"text_to_speech", "voice_clone"})
CKPT = os.environ.get("F5_CKPT_FILE", "")
VOCAB = os.environ.get("F5_VOCAB_FILE", "")
_tts = None


def warmup() -> None:
    global _tts
    from f5_tts.api import F5TTS

    _tts = F5TTS(ckpt_file=CKPT, vocab_file=VOCAB) if CKPT else F5TTS()


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    if inputs.audio is None:
        raise JobError("échantillon de voix requis : ce worker ne possède aucune voix par défaut (invalid)")
    sample = to_wav16k(inputs.audio, work / "ref.wav")
    secs = duration(sample)
    if job.task == "voice_clone":
        if not 3 <= secs <= 60:
            raise JobError(f"échantillon de {secs:.1f} s : 3 à 60 s attendues (invalid)")
        digest = hashlib.sha256(sample.read_bytes()).hexdigest()[:24]
        return Produced(json={"voice_id": f"zs:{digest}", "sample_seconds": round(secs, 2)}, meta={"sample_seconds": secs})
    if not job.text:
        raise JobError("texte requis (invalid)")
    if _tts is None:
        warmup()
    progress(20)
    out = work / "out.wav"
    # Texte de référence vide : F5-TTS le transcrit automatiquement (Whisper).
    _tts.infer(ref_file=str(sample), ref_text=str(job.param("reference_text", "")), gen_text=job.text,
               file_wave=str(out), speed=job.speed or 1.0, seed=job.seed if job.seed is not None else -1)
    return Produced(file=out, mime="audio/wav", meta={"characters": len(job.text), "output_seconds": duration(out)})
