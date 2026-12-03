"""Outils FFmpeg partagés (présents dans toutes les images vidéo/audio)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path


def run(args: list[str]) -> None:
    r = subprocess.run(args, capture_output=True, text=True, timeout=3600)
    if r.returncode != 0:
        raise RuntimeError(f"{args[0]} : {r.stderr[-400:]}")


def duration(path: Path) -> float:
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", str(path)], capture_output=True, text=True, timeout=60)
    return float(json.loads(r.stdout or "{}").get("format", {}).get("duration") or 0)


def still_video(image: Path, seconds: float, out: Path, fps: int = 25) -> Path:
    """Vidéo fixe à partir d'une image (entrée des modèles de lip-sync vidéo→vidéo)."""
    run(["ffmpeg", "-y", "-loop", "1", "-i", str(image), "-t", f"{seconds:.2f}", "-r", str(fps),
         "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p", "-c:v", "libx264", "-preset", "veryfast", str(out)])
    return out


def to_wav16k(src: Path, out: Path) -> Path:
    run(["ffmpeg", "-y", "-i", str(src), "-ac", "1", "-ar", "16000", str(out)])
    return out
