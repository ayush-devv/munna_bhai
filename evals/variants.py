"""Generate preprocess variants (scale / crop / quality) for eval expansion."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Variant:
    name: str
    scale: float = 1.0


DEFAULT_VARIANTS: tuple[Variant, ...] = (
    Variant("base", 1.0),
    Variant("scale_0_9", 0.9),
    Variant("scale_1_1", 1.1),
    Variant("crop_inset", 1.0),
    Variant("dark", 1.0),
)


def expand_golden(golden_dir: Path) -> list[Path]:
    return sorted(golden_dir.glob("*.png"))