"""Afspil historiske dage, som var de kørt i drift."""

import logging
from datetime import date, timedelta
from pathlib import Path

from dateutil.relativedelta import relativedelta

from spotpris_model.data import read_prices
from spotpris_model.train import train
from spotpris_serving.files import day_file
from spotpris_serving.jobs import evaluate_days, save_prediction
from spotpris_serving.predict import AREA, load_model
from spotpris_serving.retrain import known_before, retrain

log = logging.getLogger(__name__)


def replay(root: Path, start: date, end: date, force: bool = False) -> dict:
    """Forudsig hver dag kun med priser før dagen og gentræn hver måned fra `start`."""
    if end < start:
        raise ValueError("--to ligger før --from")
    prices = read_prices(AREA, root)
    if not (root / "models" / "current.json").exists():
        train(end=start - timedelta(days=1), root=root, prices=known_before(prices, start))

    day, months, retrains, written = start, 1, [], 0
    while day <= end:
        # Al afskæring sker her: intet længere nede kan se dag D eller senere.
        known = known_before(prices, day)
        missing = force or not day_file(root, "predictions", day).exists()
        # Regnet fra start, så en kort måned ikke flytter de senere datoer.
        if day == start + relativedelta(months=months):
            months += 1
            if missing:
                retrains.append(retrain(root, as_of=day, prices=known))
                log.info("gentræning: %s", retrains[-1])
        if missing and save_prediction(root, load_model(root), known, day, force):
            written += 1
        day += timedelta(days=1)

    evaluations = evaluate_days(root)
    return {"predictions": written, "evaluations": len(evaluations), "retrains": retrains}
