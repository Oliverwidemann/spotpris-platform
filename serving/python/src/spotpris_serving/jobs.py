"""Daglige jobs: forudsig en dato og evaluér mod de rigtige priser."""

import logging
from datetime import date
from pathlib import Path

import numpy as np
import pandas as pd

from spotpris_model.data import read_prices
from spotpris_model.features import local_hours
from spotpris_serving.files import day_file, days_in, read_json, write_json
from spotpris_serving.predict import AREA, Model, load_model, predict_day

log = logging.getLogger(__name__)


def save_prediction(
    root: Path, model: Model, prices: pd.Series, day: date, force: bool = False
) -> Path | None:
    """Gem forudsigelsen for `day`. None betyder, at den fandtes i forvejen."""
    path = day_file(root, "predictions", day)
    if path.exists() and not force:
        return None
    # En model, der har set dagens priser, ville pynte på den målte fejl.
    if model.train_end >= day:
        raise ValueError(f"modellen har trænet til {model.train_end} og kan ikke forudsige {day}")
    write_json(path, predict_day(model, prices, day))
    day_file(root, "evaluations", day).unlink(missing_ok=True)  # hørte til den gamle
    return path


def predict(root: Path, day: date, force: bool = False) -> Path | None:
    # Findes filen, lykkes jobbet uden model og priser, så en gentagelse er harmløs.
    if day_file(root, "predictions", day).exists() and not force:
        return None
    return save_prediction(root, load_model(root), read_prices(AREA, root), day, force)


def score(prediction: dict, prices: pd.Series) -> dict | None:
    """Evaluering af én forudsigelse, eller None hvis døgnets priser ikke alle er kendt."""
    day = date.fromisoformat(prediction["date"])
    actual = prices.reindex(local_hours(day))
    if actual.isna().any():
        return None
    frame = pd.DataFrame(prediction["hours"])
    frame.index = pd.to_datetime(frame["hour_utc"], utc=True)
    frame["actual"] = actual.reindex(frame.index)
    # Model og baseline måles på de samme timer, ellers er de ikke sammenlignelige.
    frame = frame.dropna(subset=["actual", "baseline_eur"])
    if frame.empty:
        return None

    def mae(column: str) -> float:
        return float(np.abs(frame[column].astype("float64") - frame["actual"]).mean())

    return {
        "date": prediction["date"],
        "model_version": prediction["model_version"],
        "mae_model": mae("price_eur"),
        "mae_baseline": mae("baseline_eur"),
        "hours": len(frame),
    }


def evaluate_days(root: Path, day: date | None = None) -> list[dict]:
    """Evaluér `day`, eller alle forudsigelser der endnu ikke er evalueret."""
    if day is None:
        done = set(days_in(root, "evaluations"))
        pending = [d for d in days_in(root, "predictions") if d not in done]
    else:
        pending = [day]
    if not pending:
        return []
    prices = read_prices(AREA, root)
    results = []
    for d in pending:
        result = score(read_json(day_file(root, "predictions", d)), prices)
        if result is None:
            log.info("%s: priserne er ikke kendt endnu", d)
            continue
        write_json(day_file(root, "evaluations", d), result)
        results.append(result)
    return results
