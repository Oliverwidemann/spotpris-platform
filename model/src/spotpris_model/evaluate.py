"""MAE og RMSE for modellen og "samme pris som i går" på et interval."""

import argparse
import json
from datetime import date
from pathlib import Path

import joblib
import numpy as np

from spotpris_model.data import data_dir, read_prices
from spotpris_model.features import build_features, feature_matrix
from spotpris_model.train import rows_between


def errors(prediction: np.ndarray, actual: np.ndarray) -> tuple[float, float]:
    diff = np.asarray(prediction) - np.asarray(actual)
    return float(np.abs(diff).mean()), float(np.sqrt((diff**2).mean()))


def evaluate(start: date, end: date, root: Path | None = None) -> dict:
    root = root or data_dir()
    current = (root / "models" / "current").resolve()  # alle filer fra samme version
    model = joblib.load(current / "model.joblib")
    meta = json.loads((current / "meta.json").read_text())
    rows = rows_between(build_features(read_prices("DK1", root)), start, end)
    if rows.empty:
        raise ValueError("ingen data i perioden")

    actual = rows["price"].to_numpy()
    mae_model, rmse_model = errors(model.predict(feature_matrix(rows)), actual)
    mae_baseline, rmse_baseline = errors(rows["price_d1"].to_numpy(), actual)
    return {
        "model_version": meta["version"],
        "start": start.isoformat(),
        "end": end.isoformat(),
        "hours": len(rows),
        "mae_model": mae_model,
        "mae_baseline": mae_baseline,
        "rmse_model": rmse_model,
        "rmse_baseline": rmse_baseline,
        # Tal fra en periode, modellen har set, siger intet om fremtiden.
        "overlaps_training": start.isoformat() <= meta["train_end"],
    }


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="spotpris_model.evaluate")
    parser.add_argument("--start", type=date.fromisoformat, required=True)
    parser.add_argument("--end", type=date.fromisoformat, required=True)
    args = parser.parse_args(argv)
    print(json.dumps(evaluate(args.start, args.end), indent=2))


if __name__ == "__main__":
    main()
