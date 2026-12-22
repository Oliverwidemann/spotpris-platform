"""Stier og JSON-filer for forudsigelser og evalueringer."""

import json
from datetime import date
from pathlib import Path

from spotpris_model.data import atomic_write
from spotpris_serving.predict import AREA


def day_file(root: Path, kind: str, day: date) -> Path:
    """`kind` er "predictions" eller "evaluations"."""
    return root / kind / AREA / f"{day.isoformat()}.json"


def days_in(root: Path, kind: str) -> list[date]:
    # Mønstret udelukker de midlertidige filer fra atomiske skrivninger.
    names = (root / kind / AREA).glob("????-??-??.json")
    return sorted(date.fromisoformat(path.stem) for path in names)


def write_json(path: Path, content: dict) -> None:
    text = json.dumps(content, indent=2, allow_nan=False)
    atomic_write(path, lambda tmp: tmp.write_text(text))


def read_json(path: Path) -> dict:
    return json.loads(path.read_text())
