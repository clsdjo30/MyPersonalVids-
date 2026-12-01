"""Exécution d'un job : validation, récupération des médias, inférence, téléversement.

Chaque famille (``studio_worker.families.<nom>``) expose ``TASKS`` (tâches acceptées) et
``infer(job, inputs, workdir, progress) -> Produced``. Le chargement des modèles est fait une
seule fois par processus (démarrage à froid), puis réutilisé entre les jobs.
"""

from __future__ import annotations

import importlib
import logging
import os
import shutil
import tempfile
import time
import traceback
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Protocol

from pydantic import ValidationError

from . import fake
from .contract import JobInput, Result
from .io import TransferError, download, upload

log = logging.getLogger("studio_worker")

Progress = Callable[[int], None]


@dataclass
class Inputs:
    image: Path | None = None
    audio: Path | None = None
    video: Path | None = None
    references: list[Path] = field(default_factory=list)


@dataclass
class Produced:
    file: Path | None = None
    mime: str | None = None
    text: str | None = None
    json: Any = None
    segments: list[dict[str, Any]] = field(default_factory=list)
    meta: dict[str, Any] = field(default_factory=dict)


class Family(Protocol):
    TASKS: frozenset[str]

    def infer(self, job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced: ...


class JobError(Exception):
    """Erreur attendue, renvoyée telle quelle au studio (pas de trace interne)."""


def load_family(name: str) -> Family:
    if os.environ.get("STUDIO_WORKER_FAKE") == "1":
        return fake.FakeFamily(name)
    return importlib.import_module(f"studio_worker.families.{name}")  # type: ignore[return-value]


def _suffix(url: str, default: str) -> str:
    path = url.split("?", 1)[0]
    ext = os.path.splitext(path)[1].lower()
    return ext if 1 < len(ext) <= 6 else default


def fetch_inputs(job: JobInput, work: Path) -> Inputs:
    i = Inputs()
    if job.image_url:
        i.image = download(job.image_url, work / f"image{_suffix(job.image_url, '.png')}")
    if job.audio_url:
        i.audio = download(job.audio_url, work / f"audio{_suffix(job.audio_url, '.wav')}")
    if job.video_url:
        i.video = download(job.video_url, work / f"video{_suffix(job.video_url, '.mp4')}")
    for n, u in enumerate(job.reference_urls):
        i.references.append(download(u, work / f"ref{n}{_suffix(u, '.png')}"))
    return i


def execute(family: Family, raw: dict[str, Any], progress: Progress = lambda _p: None) -> dict[str, Any]:
    """Traite une entrée brute et renvoie la sortie normalisée (ou ``{"error": ...}``)."""
    started = time.monotonic()
    try:
        job = JobInput.model_validate(raw)
    except ValidationError as e:
        return {"error": "entrée invalide (validation) : " + "; ".join(f"{'.'.join(map(str, x['loc']))}: {x['msg']}" for x in e.errors()[:5])}
    if job.task not in family.TASKS:
        return {"error": f"tâche non prise en charge par ce worker (invalid) : {job.task}"}
    work = Path(tempfile.mkdtemp(prefix=f"job-{job.job_id[:36]}-"))
    try:
        inputs = fetch_inputs(job, work)
        progress(5)
        p = family.infer(job, inputs, work, progress)
        res = Result()
        res.text, res.json, res.segments = p.text, p.json, p.segments
        res.meta.update(p.meta)
        if p.file is not None:
            if not job.outputs:
                raise JobError("aucune destination de sortie fournie (invalid)")
            target = job.outputs[0]
            upload(p.file, target.put_url, p.mime or target.mime)
            res.artifacts.append({"key": target.key, "mime": p.mime or target.mime})
            res.meta["bytes"] = p.file.stat().st_size
        res.meta["worker_seconds"] = round(time.monotonic() - started, 3)
        res.meta.setdefault("model", job.model.slug)
        return res.to_dict()
    except (JobError, TransferError) as e:
        return {"error": str(e)}
    except Exception as e:  # noqa: BLE001 — toute panne d'inférence est rapportée au studio
        log.error("échec du job %s : %s", job.job_id, traceback.format_exc())
        return {"error": f"échec d'inférence : {type(e).__name__}: {str(e)[:300]}"}
    finally:
        shutil.rmtree(work, ignore_errors=True)


def serve(name: str) -> None:
    """Point d'entrée d'une image RunPod : ``python -m studio_worker.runtime <famille>``."""
    import runpod  # dépendance des images uniquement

    logging.basicConfig(level=logging.INFO)
    family = load_family(name)
    if hasattr(family, "warmup"):
        family.warmup()  # chargement des poids au démarrage du worker, pas au premier job

    def handler(event: dict[str, Any]) -> dict[str, Any]:
        def progress(pct: int) -> None:
            try:
                runpod.serverless.progress_update(event, {"progress": max(0, min(99, int(pct)))})
            except Exception:  # noqa: BLE001 — la progression est indicative
                pass

        return execute(family, event.get("input") or {}, progress)

    runpod.serverless.start({"handler": handler})


if __name__ == "__main__":
    import sys

    serve(sys.argv[1])
