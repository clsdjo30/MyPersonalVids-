"""Vidéo générative : Wan 2.2 TI2V-5B (Apache-2.0) via diffusers, texte→vidéo et image→vidéo."""

from __future__ import annotations

import os
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress

TASKS = frozenset({"image_to_video", "text_to_video"})
MODEL_ID = os.environ.get("MODEL_ID", "Wan-AI/Wan2.2-TI2V-5B-Diffusers")
FPS = 24
_pipes: dict = {}


def warmup() -> None:
    import torch
    from diffusers import AutoencoderKLWan, WanImageToVideoPipeline, WanPipeline

    vae = AutoencoderKLWan.from_pretrained(MODEL_ID, subfolder="vae", torch_dtype=torch.float32)
    t2v = WanPipeline.from_pretrained(MODEL_ID, vae=vae, torch_dtype=torch.bfloat16).to("cuda")
    _pipes["t2v"] = t2v
    _pipes["i2v"] = WanImageToVideoPipeline.from_pipe(t2v)
    _pipes["torch"] = torch


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    from diffusers.utils import export_to_video
    from PIL import Image

    if not _pipes:
        warmup()
    torch = _pipes["torch"]
    if not job.prompt:
        raise JobError("consigne requise (invalid)")
    portrait = (job.aspect or "9:16") in ("9:16", "4:5", "3:4")
    w, h = (704, 1280) if portrait else (1280, 704)
    secs = min(job.duration_s or 5.0, float(job.param("max_seconds", 5)))
    frames = int(secs * FPS) // 4 * 4 + 1
    steps = int(job.param("steps", 30))
    seed = job.seed if job.seed is not None else int.from_bytes(os.urandom(4), "big")

    def cb(_p, i, _t, kw):
        progress(5 + int(85 * (i + 1) / steps))
        return kw

    args = dict(prompt=job.prompt, negative_prompt=job.negative_prompt or "", height=h, width=w, num_frames=frames,
                num_inference_steps=steps, guidance_scale=float(job.param("guidance", 5.0)),
                generator=torch.Generator("cuda").manual_seed(seed), callback_on_step_end=cb)
    if job.task == "image_to_video":
        if inputs.image is None:
            raise JobError("image de départ requise (invalid)")
        video = _pipes["i2v"](image=Image.open(inputs.image).convert("RGB").resize((w, h)), **args).frames[0]
    else:
        video = _pipes["t2v"](**args).frames[0]
    out = work / "out.mp4"
    export_to_video(video, str(out), fps=FPS)
    return Produced(file=out, mime="video/mp4", meta={"seed": seed, "frames": frames, "fps": FPS, "width": w, "height": h, "duration_s": frames / FPS, "model_id": MODEL_ID})
