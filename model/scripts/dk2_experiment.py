"""Forsøg: hjælper DK2's pris fra D-1 som ekstra feature? Se docs/eksperimenter.md.

Kør fra roden: DATA_DIR=... uv run python model/scripts/dk2_experiment.py [--fetch]
"""

import argparse
import json
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import date, timedelta

import numpy as np
import pandas as pd

from spotpris_model.data import hourly_from_records, read_prices, write_prices
from spotpris_model.features import FEATURES, build_features
from spotpris_model.train import TRAIN_START, new_model, rows_between

API = "https://api.energidataservice.dk/dataset/"


def fetch(dataset: str, start: str, end: str) -> pd.DataFrame:
    query = urllib.parse.urlencode(
        {"start": start, "end": end, "filter": json.dumps({"PriceArea": ["DK2"]}), "limit": 0}
    )
    request = urllib.request.Request(
        f"{API}{dataset}?{query}", headers={"User-Agent": "spotpris-platform"}
    )
    for attempt in range(6):
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                return pd.DataFrame(json.load(response)["records"])
        except urllib.error.HTTPError as error:
            if error.code != 429 or attempt == 5:
                raise
            time.sleep(int(error.headers.get("Retry-After") or 30 * (attempt + 1)))
    raise AssertionError("uopnåelig")


def fetch_dk2(last_day: date) -> None:
    elspot = fetch("Elspotprices", "2019-01-01T00:00", "2025-10-01T00:00")
    time.sleep(5)
    end = f"{last_day + timedelta(days=1)}T00:00"
    dayahead = fetch("DayAheadPrices", "2025-10-01T00:00", end)
    write_prices(hourly_from_records(elspot, dayahead), "DK2")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--fetch", action="store_true", help="hent DK2 fra Energi Data Service")
    args = parser.parse_args()

    dk1 = read_prices("DK1")
    if args.fetch:
        fetch_dk2(dk1.index[-1].tz_convert("Europe/Copenhagen").date())

    frame = build_features(dk1)
    # Samme opslagsregel som price_d1, så sommer- og vintertid behandles ens.
    frame["dk2_d1"] = build_features(read_prices("DK2").reindex(dk1.index))["price_d1"]
    frame = frame.dropna(subset=["dk2_d1"])
    train = rows_between(frame, TRAIN_START, date(2024, 12, 31))
    val = rows_between(frame, date(2025, 1, 1), date(2025, 12, 31))
    actual = val["price"].to_numpy()

    absolute = {"baseline": np.abs(val["price_d1"].to_numpy() - actual)}
    for name, columns in (("9 features", FEATURES), ("+ dk2_d1", [*FEATURES, "dk2_d1"])):
        model = new_model().fit(train[columns].to_numpy("float64"), train["price"].to_numpy())
        diff = model.predict(val[columns].to_numpy("float64")) - actual
        absolute[name] = np.abs(diff)
        print(
            f"{name}: MAE {np.abs(diff).mean():.3f}  RMSE {np.sqrt((diff**2).mean()):.3f}"
            f"  rækker train/val {len(train)}/{len(val)}"
        )
    print(f"baseline: MAE {absolute['baseline'].mean():.3f}")

    # Er forskellen større end støjen? Blok-bootstrap over uger, fordi nabotimer hænger sammen.
    gain = pd.Series(absolute["9 features"] - absolute["+ dk2_d1"], index=val.index)
    weeks = [g.to_numpy() for _, g in gain.groupby(gain.index.strftime("%G-%V"))]
    rng = np.random.default_rng(0)
    means = [
        np.concatenate([weeks[i] for i in rng.integers(0, len(weeks), len(weeks))]).mean()
        for _ in range(5000)
    ]
    low, high = np.percentile(means, [2.5, 97.5])
    print(f"gevinst {gain.mean():.3f} EUR/MWh, 95 % interval [{low:.3f}, {high:.3f}]")
    monthly = gain.groupby(gain.index.month).mean()
    print(f"måneder med gevinst: {(monthly > 0).sum()} af {len(monthly)}")


if __name__ == "__main__":
    main()
