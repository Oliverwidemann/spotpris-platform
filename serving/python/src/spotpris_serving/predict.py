"""Forudsigelsen af ét døgn. API'et og jobs bruger samme funktion, så svarene er ens."""

import json
from dataclasses import dataclass
from datetime import date, datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import joblib
import numpy as np
import pandas as pd

from spotpris_model.features import TZ, feature_matrix, features_for_date
from spotpris_model.train import current_model_dir

AREA = "DK1"


@dataclass(frozen=True)
class Model:
    estimator: object
    meta: dict

    @property
    def version(self) -> str:
        return self.meta["version"]

    @property
    def train_end(self) -> date:
        return date.fromisoformat(self.meta["train_end"])


def load_model(root: Path) -> Model:
    # Pegefilen læses én gang, så model og metadata altid er fra samme version.
    folder = current_model_dir(root)
    meta = json.loads((folder / "meta.json").read_text())
    return Model(joblib.load(folder / "model.joblib"), meta)


def today() -> date:
    """Dagens dato i Danmark, uanset containerens tidszone."""
    return datetime.now(ZoneInfo(TZ)).date()


def tomorrow() -> date:
    return today() + timedelta(days=1)


def iso_utc(timestamp: pd.Timestamp) -> str:
    return timestamp.strftime("%Y-%m-%dT%H:%M:%SZ")


def predict_day(model: Model, prices: pd.Series, day: date) -> dict:
    """Svaret fra /predict. Kaster MissingPricesError, hvis dagen før mangler."""
    features = features_for_date(prices, day)
    predictions = model.estimator.predict(feature_matrix(features))
    local_hour = features["hour_dk"].to_numpy()
    baseline = features["price_d1"].to_numpy()
    hours = [
        {
            "hour_utc": iso_utc(hour),
            "hour_dk": int(local),
            "price_eur": float(price),
            "baseline_eur": None if np.isnan(base) else float(base),
        }
        for hour, local, price, base in zip(
            features.index, local_hour, predictions, baseline, strict=True
        )
    ]
    return {
        "area": AREA,
        "date": day.isoformat(),
        "model_version": model.version,
        # Sandt, når modellen har trænet på datoen; så siger tallene intet om, hvor god den er.
        "in_sample": day <= model.train_end,
        "hours": hours,
    }
