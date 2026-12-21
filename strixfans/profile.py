"""JSON profile save/load."""
from __future__ import annotations

import json
from pathlib import Path


def save_profile(path, data: dict) -> None:
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(data, indent=2))


def load_profile(path) -> dict:
    data = json.loads(Path(path).read_text())
    if not isinstance(data, dict):
        raise ValueError("profile must be a JSON object")
    return data