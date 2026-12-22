import json
from datetime import date, timedelta
from pathlib import Path

import numpy as np
import pandas as pd
import pytest

from spotpris_model.features import (
    FEATURES,
    MissingPricesError,
    build_features,
    danish_holidays,
    features_for_date,
    local_hours,
)

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures" / "features"
# En almindelig dag, begge skiftedage og dagene efter.
DAYS = [
    date(2025, 5, 14),
    date(2025, 10, 26),
    date(2025, 10, 27),
    date(2026, 3, 29),
    date(2026, 3, 30),
]


def at(frame: pd.DataFrame, day: date, hour: int) -> pd.DataFrame:
    return frame[(frame["date_dk"] == day) & (frame["hour_dk"] == hour)]


@pytest.mark.parametrize("day", DAYS)
def test_no_price_from_day_d_or_later_affects_day_d(prices, day):
    """Leakage-testen: fremtidens priser må ikke kunne ses i dag D's features."""
    changed = prices.copy()
    changed[changed.index >= local_hours(day)[0]] += 1000

    before = build_features(prices)
    after = build_features(changed)
    mask = before["date_dk"] == day
    assert mask.sum() == len(local_hours(day))
    pd.testing.assert_frame_equal(before.loc[mask, FEATURES], after.loc[mask, FEATURES])

    pd.testing.assert_frame_equal(features_for_date(prices, day), features_for_date(changed, day))


@pytest.mark.parametrize("day", DAYS)
def test_future_features_match_training_features(prices, day):
    trained = build_features(prices)
    expected = trained.loc[trained["date_dk"] == day, FEATURES]
    pd.testing.assert_frame_equal(
        features_for_date(prices, day), expected, check_dtype=False, check_freq=False
    )


def test_row_count_follows_clock_changes(prices):
    assert len(features_for_date(prices, date(2025, 5, 14))) == 24
    assert len(features_for_date(prices, date(2026, 3, 29))) == 23
    assert len(features_for_date(prices, date(2025, 10, 26))) == 25


def test_dst_lags(prices):
    frame = build_features(prices)
    # Kl. 02 fandtes ikke 29/3, så dagen efter og ugen efter mangler værdien.
    assert np.isnan(at(frame, date(2026, 3, 30), 2)["price_d1"].item())
    assert np.isnan(at(frame, date(2026, 4, 5), 2)["price_d7"].item())
    # Kl. 02 fandtes to gange 26/10: brug gennemsnittet.
    twice = at(frame, date(2025, 10, 26), 2)["price"]
    assert len(twice) == 2
    assert at(frame, date(2025, 10, 27), 2)["price_d1"].item() == pytest.approx(twice.mean())


def test_last_hour_of_long_day_uses_yesterday(prices):
    """shift(24) ville her give en pris fra samme døgn."""
    frame = build_features(prices)
    today = at(frame, date(2025, 10, 26), 23)["price_d1"].item()
    assert today == at(frame, date(2025, 10, 25), 23)["price"].item()


def test_daily_stats(prices):
    day = date(2025, 5, 14)
    yesterday = prices[prices.index.isin(local_hours(day - timedelta(days=1)))]
    row = features_for_date(prices, day).iloc[0]
    assert row["d1_mean"] == pytest.approx(yesterday.mean())
    assert (row["d1_min"], row["d1_max"]) == (yesterday.min(), yesterday.max())


def test_missing_yesterday_raises(prices):
    day = date(2025, 5, 14)
    gap = prices.drop(local_hours(day - timedelta(days=1))[5])
    with pytest.raises(MissingPricesError):
        features_for_date(gap, day)


def test_holidays():
    assert date(2023, 5, 5) in danish_holidays(2023)  # store bededag
    assert date(2024, 4, 26) not in danish_holidays(2024)
    assert date(2026, 4, 3) in danish_holidays(2026)  # langfredag
    assert len(danish_holidays(2023)) == 11
    assert len(danish_holidays(2026)) == 10


@pytest.mark.parametrize("path", sorted(FIXTURES.glob("*.json")), ids=lambda p: p.stem)
def test_fixtures_match_code(path):
    """Fanger, at koden ændres, uden at facitfilerne til Rust laves igen."""
    fixture = json.loads(path.read_text())
    index = pd.DatetimeIndex([p["hour_utc"] for p in fixture["prices"]])
    series = pd.Series([p["price_eur"] for p in fixture["prices"]], index=index)
    frame = features_for_date(series, date.fromisoformat(fixture["date"]))

    expected = np.array([r["features"] for r in fixture["rows"]], dtype="float64")
    np.testing.assert_allclose(frame.to_numpy(dtype="float64"), expected, rtol=0, atol=1e-9)
    assert [r["hour_utc"] for r in fixture["rows"]] == list(
        frame.index.strftime("%Y-%m-%dT%H:%M:%SZ")
    )


def test_fixtures_exist():
    assert len(list(FIXTURES.glob("*.json"))) >= 6
