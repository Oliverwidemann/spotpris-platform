from datetime import date

import numpy as np
import pandas as pd
import pytest

from spotpris_model.data import write_prices
from spotpris_model.train import train


def synthetic_prices() -> pd.Series:
    """Syntetiske timepriser hen over begge skift mellem sommer- og vintertid."""
    hours = pd.date_range("2025-01-01", "2026-05-01", freq="h", tz="UTC", unit="us")
    rng = np.random.default_rng(1)
    daily = 60 + 30 * np.sin(2 * np.pi * hours.hour / 24)
    return pd.Series(daily + rng.normal(0, 10, len(hours)), index=hours, name="price_eur")


@pytest.fixture
def prices() -> pd.Series:
    return synthetic_prices()


@pytest.fixture
def data_root(tmp_path, prices):
    write_prices(prices, "DK1", tmp_path)
    return tmp_path


@pytest.fixture
def trained_root(data_root):
    train(start=date(2025, 1, 1), end=date(2025, 8, 31), root=data_root)
    return data_root
