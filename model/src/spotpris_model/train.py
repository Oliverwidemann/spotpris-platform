"""Træn modellen på $DATA_DIR og gem den som ny version."""

import argparse
import json
from datetime import UTC, date, datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import joblib
import numpy as np
import pandas as pd
from sklearn.ensemble import HistGradientBoostingRegressor

from spotpris_model.data import atomic_write, data_dir, read_prices
from spotpris_model.export import to_json
from spotpris_model.features import FEATURES, TZ, build_features, feature_matrix

TRAIN_START = date(2019, 11, 1)
# Fundet med RandomizedSearchCV i E3 (2 folds på hver et år).
PARAMS = {
    "l2_regularization": 1.6313946190943742,
    "learning_rate": 0.04950978760714172,
    "loss": "absolute_error",
    "max_iter": 247,
    "max_leaf_nodes": 29,
    "min_samples_leaf": 414,
    "early_stopping": False,  # tilfældig intern validering passer ikke til en tidsserie
    "random_state": 42,
}


def yesterday() -> date:
    """I går i Danmark. Senere priser kan ligge i filen, men dem har modellen ikke "set"."""
    return datetime.now(ZoneInfo(TZ)).date() - timedelta(days=1)


def rows_between(frame: pd.DataFrame, start: date, end: date) -> pd.DataFrame:
    """Rækker i perioden (begge datoer med) uden manglende værdier."""
    inside = frame[(frame["date_dk"] >= start) & (frame["date_dk"] <= end)]
    return inside.dropna(subset=[*FEATURES, "price"])


def new_model() -> HistGradientBoostingRegressor:
    return HistGradientBoostingRegressor(**PARAMS)


def set_current(models: Path, version: str) -> None:
    """Pegefil frem for symlink: den virker også på Azure Blob Storage."""
    pointer = json.dumps({"version": version})
    atomic_write(models / "current.json", lambda tmp: tmp.write_text(pointer))


def current_model_dir(root: Path) -> Path:
    """Mappen med den model, der er i brug. Læs alle filer herfra."""
    pointer = json.loads((root / "models" / "current.json").read_text())
    return root / "models" / pointer["version"]


def fit(frame: pd.DataFrame, start: date, end: date) -> tuple:
    """Træn på perioden i en feature-tabel. Returnerer modellen og de brugte rækker."""
    rows = rows_between(frame, start, end)
    if rows.empty:
        raise ValueError("ingen træningsdata i perioden")
    return new_model().fit(feature_matrix(rows), rows["price"].to_numpy()), rows


def train(
    start: date = TRAIN_START,
    end: date | None = None,
    root: Path | None = None,
    prices: pd.Series | None = None,
    extra_metrics: dict | None = None,
) -> Path:
    """Træn og gem som ny, gældende version. `end` er som standard i går.

    `prices` bruges, når data skal afskæres.
    """
    root = root or data_dir()
    frame = build_features(read_prices("DK1", root) if prices is None else prices)
    model, rows = fit(frame, start, end or yesterday())
    error = model.predict(feature_matrix(rows)) - rows["price"].to_numpy()

    now = datetime.now(UTC)
    version = now.strftime("%Y%m%dT%H%M%S%fZ")
    models = root / "models"
    target = models / version
    target.mkdir(parents=True)
    meta = {
        "version": version,
        "trained_at": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "area": "DK1",
        "train_start": rows["date_dk"].min().isoformat(),
        "train_end": rows["date_dk"].max().isoformat(),
        "features": FEATURES,
        "metrics": {
            "train_rows": len(rows),
            "train_mae": float(np.abs(error).mean()),
            "train_rmse": float(np.sqrt((error**2).mean())),
            **(extra_metrics or {}),
        },
    }
    atomic_write(target / "model.joblib", lambda tmp: joblib.dump(model, tmp))
    exported = json.dumps(to_json(model), allow_nan=False)
    atomic_write(target / "model.json", lambda tmp: tmp.write_text(exported))
    atomic_write(target / "meta.json", lambda tmp: tmp.write_text(json.dumps(meta, indent=2)))
    set_current(models, version)
    return target


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="spotpris_model.train")
    parser.add_argument("--train-start", type=date.fromisoformat, default=TRAIN_START)
    parser.add_argument("--train-end", type=date.fromisoformat, help="standard: i går (dansk tid)")
    args = parser.parse_args(argv)
    target = train(args.train_start, args.train_end)
    print((target / "meta.json").read_text())


if __name__ == "__main__":
    main()
