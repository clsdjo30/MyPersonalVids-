"""Détourage (BiRefNet, MIT) et agrandissement ×4 (Swin2SR, Apache-2.0)."""

from __future__ import annotations

import os
from pathlib import Path

from ..contract import JobInput
from ..runtime import Inputs, JobError, Produced, Progress

TASKS = frozenset({"background_removal", "upscale"})
MATTING_ID = os.environ.get("MATTING_MODEL_ID", "ZhengPeng7/BiRefNet")
UPSCALE_ID = os.environ.get("UPSCALE_MODEL_ID", "caidas/swin2SR-classical-sr-x4-64")
_m: dict = {}


def warmup() -> None:
    import torch
    from transformers import AutoImageProcessor, AutoModelForImageSegmentation, Swin2SRForImageSuperResolution

    _m["seg"] = AutoModelForImageSegmentation.from_pretrained(MATTING_ID, trust_remote_code=True).to("cuda").eval().half()
    _m["sr_proc"] = AutoImageProcessor.from_pretrained(UPSCALE_ID)
    _m["sr"] = Swin2SRForImageSuperResolution.from_pretrained(UPSCALE_ID).to("cuda").eval()
    _m["torch"] = torch


def infer(job: JobInput, inputs: Inputs, work: Path, progress: Progress) -> Produced:
    import numpy as np
    from PIL import Image

    if not _m:
        warmup()
    torch = _m["torch"]
    if inputs.image is None:
        raise JobError("image d'entrée requise (invalid)")
    img = Image.open(inputs.image).convert("RGB")
    out = work / "out.png"
    if job.task == "background_removal":
        from torchvision import transforms

        tf = transforms.Compose([transforms.Resize((1024, 1024)), transforms.ToTensor(), transforms.Normalize([0.485, 0.456, 0.406], [0.229, 0.224, 0.225])])
        with torch.no_grad():
            pred = _m["seg"](tf(img).unsqueeze(0).to("cuda").half())[-1].sigmoid().cpu()[0].squeeze()
        mask = transforms.ToPILImage()(pred).resize(img.size)
        img.putalpha(mask)
        img.save(out)
        return Produced(file=out, mime="image/png", meta={"model_id": MATTING_ID})
    progress(30)
    with torch.no_grad():
        px = _m["sr_proc"](img, return_tensors="pt").pixel_values.to("cuda")
        rec = _m["sr"](pixel_values=px).reconstruction.squeeze().float().cpu().clamp(0, 1).numpy()
    arr = (np.moveaxis(rec, 0, -1) * 255).round().astype("uint8")
    Image.fromarray(arr).crop((0, 0, img.width * 4, img.height * 4)).save(out)
    return Produced(file=out, mime="image/png", meta={"model_id": UPSCALE_ID, "scale": 4})
