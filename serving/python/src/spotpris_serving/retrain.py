"""Gentræning, hvor en ny model tages i brug, medmindre den er tydeligt dårligere."""

from datetime import date, timedelta
from pathlib import Path

import numpy as np
import pandas as pd

from spotpris_model.data import read_prices
from spotpris_model.evaluate import errors
from spotpris_model.features import build_features, feature_matrix, local_hours
from spotpris_model.train import TRAIN_START, fit, rows_between, train
from spotpris_serving.predict import AREA, Model, load_model, today

HOLDOUT_DAYS = 28
# Så meget højere MAE end referencen må kandidaten have, før den afvises. Mindre forskelle
# er støj, så reglen er et sikkerhedstjek og ikke et bevis for, at den nye er bedre.
MARGIN = 0.03


def known_before(prices: pd.Series, day: date) -> pd.Series:
    """Priserne før `day` i dansk tid. Alt, hvad en kørsel den dag må se."""
    return prices[prices.index < local_hours(day)[0]]


def acceptable(mae_candidate: float, mae_reference: float) -> bool:
    return mae_candidate <= mae_reference * (1 + MARGIN)


def compare(frame: pd.DataFrame, current: Model | None, as_of: date) -> dict:
    """Vurdér opskriften på de seneste 28 dage, som hverken den eller modstanderen har set."""
    start, end = as_of - timedelta(days=HOLDOUT_DAYS), as_of - timedelta(days=1)
    holdout, _ = fit(frame, TRAIN_START, start - timedelta(days=1))
    rows = rows_between(frame, start, end)
    if rows.empty:
        raise ValueError("ingen data i sammenligningsperioden")
    x, actual = feature_matrix(rows), rows["price"].to_numpy()

    def mae(prediction: np.ndarray) -> float:
        return errors(prediction, actual)[0]

    result = {
        "window_start": start.isoformat(),
        "window_end": end.isoformat(),
        "hours": len(rows),
        "mae_candidate": mae(holdout.predict(x)),
        "mae_baseline": mae(rows["price_d1"].to_numpy()),
        "mae_current": None,
        "compared_with": "none",
        "margin": MARGIN,
    }
    if current is None:
        return result | {"promoted": True}
    if current.train_end < start:
        result["mae_current"] = mae(current.estimator.predict(x))
        result["compared_with"] = "current"
        limit = result["mae_current"]
    else:
        # Den nuværende har set perioden, så et direkte opgør ville være snyd.
        result["compared_with"] = "baseline"
        limit = result["mae_baseline"]
    return result | {"promoted": acceptable(result["mae_candidate"], limit)}


def retrain(root: Path, as_of: date | None = None, prices: pd.Series | None = None) -> dict:
    """Træn på data til og med dagen før `as_of` (standard: i dag)."""
    as_of = as_of or today()
    prices = known_before(read_prices(AREA, root) if prices is None else prices, as_of)
    yesterday = local_hours(as_of - timedelta(days=1))
    if not yesterday.isin(prices.dropna().index).all():
        raise ValueError(f"priserne for {as_of - timedelta(days=1)} mangler; kør hentningen først")

    has_model = (root / "models" / "current.json").exists()
    current = load_model(root) if has_model else None
    result = {"as_of": as_of.isoformat()} | compare(build_features(prices), current, as_of)
    result["version"] = None
    if result["promoted"]:
        # Den udgivne model får også de 28 dage med; sammenligningen gemmes i meta.json.
        target = train(
            end=as_of - timedelta(days=1),
            root=root,
            prices=prices,
            extra_metrics={"holdout": dict(result)},
        )
        result["version"] = target.name
    return result
