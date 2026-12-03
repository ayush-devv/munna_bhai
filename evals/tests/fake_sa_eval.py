"""Stand-in for the Rust sa-eval binary (used via SA_EVAL_CMD in tests).

Usage: fake_sa_eval.py --golden <dir> --config <pipeline.toml>
Env:   FAKE_SA_TIERS  path to JSON {id: tier} (default tier "Fast")
       FAKE_SA_EXIT   exit with this code before printing anything
"""

import argparse
import json
import os
import sys
from pathlib import Path


def main() -> int:
    if os.environ.get("FAKE_SA_EXIT"):
        print("fake sa-eval failing on purpose", file=sys.stderr)
        return int(os.environ["FAKE_SA_EXIT"])
    p = argparse.ArgumentParser()
    p.add_argument("--golden", type=Path, required=True)
    p.add_argument("--config", type=Path, required=True)
    a = p.parse_args()
    assert a.golden.is_absolute() and a.config.is_absolute()
    tiers = json.loads(Path(os.environ["FAKE_SA_TIERS"]).read_text()) if os.environ.get("FAKE_SA_TIERS") else {}
    for png in sorted(a.golden.glob("*.png")):
        tier = tiers.get(png.stem, "Fast")
        print(json.dumps({
            "id": png.stem, "tier": tier, "reason": "default", "model": f"model-{tier.lower()}",
            "body": {"model": f"model-{tier.lower()}", "max_tokens": 16, "stream": True, "system": "s",
                     "messages": [{"role": "user", "content": png.stem}]},
        }))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
