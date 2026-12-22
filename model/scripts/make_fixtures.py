"""Lav facitfilerne i fixtures/ til Rust. Kun syntetiske priser.

Kør fra roden: uv run python model/scripts/make_fixtures.py
"""

import json
from datetime import date, timedelta
from pathlib import Path

import numpy as np
import pandas as pd
from sklearn.ensemble import HistGradientBoostingRegressor

from spotpris_model.export import to_json
from spotpris_model.features import FEATURES, features_for_date, local_hours

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures"

DAYS = {
    "almindelig_dag": date(2025, 5, 14),
    "dag_med_23_timer": date(2026, 3, 29),
    "dagen_efter_23_timer": date(2026, 3, 30),
    "ugen_efter_23_timer": date(2026, 4, 5),
    "dag_med_25_timer": date(2025, 10, 26),
    "dagen_efter_25_timer": date(2025, 10, 27),
    "helligdag_langfredag": date(2026, 4, 3),
    "store_bededag_2023": date(2023, 5, 5),
    "ikke_helligdag_2024": date(2024, 4, 26),
}


def iso(timestamp: pd.Timestamp) -> str:
    return timestamp.strftime("%Y-%m-%dT%H:%M:%SZ")


def synthetic_prices(day: date, seed: int) -> pd.Series:
    """De 8 døgn før `day`; negative priser forekommer."""
    hours = local_hours(day - timedelta(days=8))
    for back in range(7, 0, -1):
        hours = hours.append(local_hours(day - timedelta(days=back)))
    values = np.random.default_rng(seed).uniform(-40, 220, len(hours)).round(2)
    return pd.Series(values, index=hours)


def feature_fixture(day: date, seed: int) -> dict:
    prices = synthetic_prices(day, seed)
    frame = features_for_date(prices, day)
    return {
        "date": day.isoformat(),
        "prices": [{"hour_utc": iso(t), "price_eur": float(p)} for t, p in prices.items()],
        "rows": [
            {
                "hour_utc": iso(t),
                "features": [None if pd.isna(v) else float(v) for v in values],
            }
            for t, *values in frame.itertuples()
        ],
    }


def model_fixture() -> tuple[dict, dict]:
    """Lille model med NaN i træningen, så træerne har begge retninger for manglende værdier."""
    rng = np.random.default_rng(7)
    low = [0, 0, 1, 0, -50, -50, 0, -100, 0]
    high = [23, 6, 12, 1, 250, 250, 200, 150, 400]
    x = rng.uniform(low, high, (3000, len(FEATURES)))
    x[:, :4] = x[:, :4].round()
    y = 0.6 * x[:, 4] + 0.3 * x[:, 5] + 2 * x[:, 0] - 15 * x[:, 3] + rng.normal(0, 5, len(x))
    x[rng.random(x.shape) < 0.08] = np.nan
    model = HistGradientBoostingRegressor(
        max_iter=15, max_leaf_nodes=12, early_stopping=False, random_state=42
    ).fit(x, y)

    exported = to_json(model)
    cases = x[:60].copy()
    cases[50] = np.nan  # alt mangler
    for i, column in enumerate(range(len(FEATURES))):
        cases[51 + i, column] = np.nan
    # Præcis på en tærskel skal man til venstre.
    for row, tree in enumerate(exported["trees"][:5]):
        cases[row, tree[0]["feature"]] = tree[0]["threshold"]
    predictions = model.predict(cases)
    return exported, {
        "cases": [
            {
                "features": [None if np.isnan(v) else float(v) for v in row],
                "prediction": float(p),
            }
            for row, p in zip(cases, predictions, strict=True)
        ]
    }


def write(path: Path, content: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(content, indent=1, allow_nan=False) + "\n")


def main() -> None:
    for seed, (name, day) in enumerate(DAYS.items()):
        write(FIXTURES / "features" / f"{name}.json", feature_fixture(day, seed))
    model, cases = model_fixture()
    write(FIXTURES / "model" / "model.json", model)
    write(FIXTURES / "model" / "cases.json", cases)


if __name__ == "__main__":
    main()
