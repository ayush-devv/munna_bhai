"""Generate perturbed copies of golden screenshots (they reuse the base image's label).

Variant ids are `<base_id>__<variant>`; `base_id()` maps them back to the label.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from pathlib import Path

from PIL import Image, ImageOps

SEP = "__"


def _scale(f: float) -> Callable[[Image.Image], Image.Image]:
    return lambda im: im.resize((round(im.width * f), round(im.height * f)), Image.Resampling.LANCZOS)


def _crop_inset(frac: float) -> Callable[[Image.Image], Image.Image]:
    def go(im: Image.Image) -> Image.Image:
        dx, dy = round(im.width * frac), round(im.height * frac)
        return im.crop((dx, dy, im.width - dx, im.height - dy))
    return go


def _dark_invert(im: Image.Image) -> Image.Image:
    return ImageOps.invert(im.convert("RGB"))


VARIANTS: dict[str, Callable[[Image.Image], Image.Image]] = {
    "scale_0_9": _scale(0.9),
    "scale_1_1": _scale(1.1),
    "crop_inset_4": _crop_inset(0.04),
    "dark_invert": _dark_invert,
}


def base_id(item_id: str) -> str:
    return item_id.split(SEP, 1)[0]


def is_variant(item_id: str) -> bool:
    return SEP in item_id


def generate(images: Iterable[Path], out_dir: Path, names: Iterable[str] | None = None) -> list[Path]:
    """Write every variant of every image into out_dir; returns the written paths."""
    out_dir.mkdir(parents=True, exist_ok=True)
    written: list[Path] = []
    selected = list(names) if names is not None else list(VARIANTS)
    for src in sorted(images):
        with Image.open(src) as im:
            im.load()
            for name in selected:
                dst = out_dir / f"{src.stem}{SEP}{name}.png"
                VARIANTS[name](im.convert("RGB")).save(dst)
                written.append(dst)
    return written
