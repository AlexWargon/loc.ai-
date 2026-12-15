"""Suggest preparation settings without writing files or starting an engine."""
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, sys.argv[1])
from strata_control import model_scan, models

path = Path(sys.argv[2]).resolve(strict=True)
split = re.fullmatch(r"(.+)-\d{5}-of-(\d{5})\.gguf", path.name, re.I)
if split:
    path = path.with_name(f"{split[1]}-00001-of-{split[2]}.gguf")
    for i in range(1, int(split[2]) + 1):
        part = path.with_name(f"{split[1]}-{i:05d}-of-{split[2]}.gguf")
        if not part.is_file():
            raise FileNotFoundError(str(part))
with path.open("rb") as stream:
    if stream.read(4) != b"GGUF":
        raise ValueError("Invalid GGUF")

size = path.stat().st_size
matches = {(b["family"], b["model"]) for b in model_scan.build_sets()
           for slot in b["slots"] if slot["role"] in ("shard1", "model")
           for pin in slot["pins"] if pin["name"].casefold() == path.name.casefold()
           and pin["size"] == size}
family = build = ""
if len(matches) == 1:
    family, build = matches.pop()
else:
    plan = models.plan_import(str(path))
    candidate = plan.get("candidate_selection")
    if candidate and not plan.get("issues"):
        family, build = candidate["family"], candidate["model"]
print(json.dumps(dict(source=str(path), label=split[1] if split else path.stem,
                      family=family, build=build)))
