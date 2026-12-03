"""Génération et retouche d'images : FLUX.1 [schnell] (Apache-2.0) via diffusers."""

from __future__ import annotations

import os
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress

TASKS = frozenset({"image_generation", "image_edit"})
MODEL_ID = os.environ.get("MODEL_ID", "black-forest-labs/FLUX.1-schnell")
_pipe = None
_img2img = None


def warmup() -> None:
    global _pipe, _img2img
    import torch
    from diffusers import FluxImg2ImgPipeline, FluxPipeline

    _pipe = FluxPipeline.from_pretrained(MODEL_ID, torch_dtype=torch.bfloat16).to("cuda")
    _img2img = FluxImg2ImgPipeline.from_pipe(_pipe)


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    import torch
    from PIL import Image

    if _pipe is None:
        warmup()
    if not job.prompt:
        raise JobError("consigne requise (invalid)")
    w, h = job.size()
    w, h = (w // 16) * 16, (h // 16) * 16
    steps = int(job.param("steps", 4))
    seed = job.seed if job.seed is not None else int.from_bytes(os.urandom(4), "big")
    gen = torch.Generator("cuda").manual_seed(seed)

    def cb(_pipe, i, _t, kw):
        progress(10 + int(80 * (i + 1) / steps))
        return kw

    common = dict(prompt=job.prompt, num_inference_steps=steps, guidance_scale=float(job.param("guidance", 0.0)),
                  generator=gen, callback_on_step_end=cb, max_sequence_length=256)
    if job.task == "image_edit":
        if inputs.image is None:
            raise JobError("image d'entrée requise (invalid)")
        src = Image.open(inputs.image).convert("RGB").resize((w, h))
        img = _img2img(image=src, strength=float(job.param("strength", 0.6)), width=w, height=h, **common).images[0]
    else:
        img = _pipe(width=w, height=h, **common).images[0]
    out = work / "out.png"
    img.save(out)
    return Produced(file=out, mime="image/png", meta={"seed": seed, "steps": steps, "width": w, "height": h, "model_id": MODEL_ID})
