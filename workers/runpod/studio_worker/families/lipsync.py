"""Synchronisation labiale : LatentSync (Apache-2.0). `talking_avatar` = image fixe animée
par l'audio (vidéo fixe générée par FFmpeg puis lip-sync)."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress
from ._media import duration, still_video

TASKS = frozenset({"lip_sync", "talking_avatar"})
REPO = Path(os.environ.get("LATENTSYNC_DIR", "/opt/LatentSync"))


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    if inputs.audio is None:
        raise JobError("piste audio requise (invalid)")
    secs = duration(inputs.audio)
    if secs <= 0 or secs > 180:
        raise JobError("audio de 0 à 180 s attendu (invalid)")
    if job.task == "talking_avatar" or inputs.video is None:
        if inputs.image is None:
            raise JobError("image ou vidéo du personnage requise (invalid)")
        video = still_video(inputs.image, secs + 0.2, work / "still.mp4")
    else:
        video = inputs.video
    progress(15)
    out = work / "out.mp4"
    steps = str(int(job.param("steps", 20)))
    r = subprocess.run(
        [sys.executable, "-m", "scripts.inference", "--unet_config_path", "configs/unet/stage2_512.yaml",
         "--inference_ckpt_path", "checkpoints/latentsync_unet.pt", "--inference_steps", steps,
         "--guidance_scale", str(job.param("guidance", 1.5)), "--video_path", str(video),
         "--audio_path", str(inputs.audio), "--video_out_path", str(out)]
        + (["--seed", str(job.seed)] if job.seed is not None else []),
        cwd=REPO, capture_output=True, text=True, timeout=3600,
    )
    if r.returncode != 0 or not out.exists():
        raise RuntimeError(f"LatentSync : {r.stderr[-400:]}")
    return Produced(file=out, mime="video/mp4", meta={"duration_s": duration(out), "steps": int(steps)})
