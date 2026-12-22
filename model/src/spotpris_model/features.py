"""Features kendt kl. 12 dagen før (D-1). Samme kode til træning og forudsigelse."""

from datetime import date, timedelta

import numpy as np
import pandas as pd
from dateutil.easter import easter

TZ = "Europe/Copenhagen"
FEATURES = [
    "hour_dk",
    "weekday",
    "month",
    "holiday",
    "price_d1",
    "price_d7",
    "d1_mean",
    "d1_min",
    "d1_max",
]


class MissingPricesError(ValueError):
    """Priserne for dagen før mangler helt eller delvist."""


def danish_holidays(year: int) -> set[date]:
    easter_day = easter(year)
    days = {date(year, 1, 1), date(year, 12, 25), date(year, 12, 26)}
    # Skærtorsdag, langfredag, påske, Kristi himmelfart og pinse
    days |= {easter_day + timedelta(days=k) for k in (-3, -2, 0, 1, 39, 49, 50)}
    if year <= 2023:
        days.add(easter_day + timedelta(days=26))  # store bededag, afskaffet fra 2024
    return days


def local_hours(day: date) -> pd.DatetimeIndex:
    """UTC-starttider for timerne i et dansk døgn: 23, 24 eller 25 stk."""
    start = pd.Timestamp(day, tz=TZ).tz_convert("UTC")
    end = pd.Timestamp(day + timedelta(days=1), tz=TZ).tz_convert("UTC")
    return pd.date_range(start, end, freq="h", inclusive="left", unit="us", name="hour_utc")


def build_features(prices: pd.Series) -> pd.DataFrame:
    """En række pr. time i `prices` (UTC-indeks) med date_dk, price og FEATURES."""
    if prices.index.tz is None:
        raise ValueError("prices skal have et tidszone-bevidst UTC-indeks")
    prices = prices.sort_index()
    local = prices.index.tz_convert(TZ)

    df = pd.DataFrame({"price": prices.to_numpy(dtype="float64")}, index=prices.index)
    df.index.name = "hour_utc"
    df["date_dk"] = local.date
    df["hour_dk"] = local.hour
    df["weekday"] = local.dayofweek
    df["month"] = local.month
    holidays = set().union(*(danish_holidays(y) for y in set(local.year)))
    df["holiday"] = df["date_dk"].isin(holidays).astype(int)

    # Opslag på (dato, lokal time) frem for shift(24), som lækker på døgn med 25 timer.
    # mean() samler de to kl. 02 om efteråret; den manglende kl. 02 om foråret giver NaN.
    lookup = df.groupby(["date_dk", "hour_dk"])["price"].mean()
    for name, n_days in (("price_d1", 1), ("price_d7", 7)):
        earlier = [d - timedelta(days=n_days) for d in df["date_dk"]]
        keys = pd.MultiIndex.from_arrays([earlier, df["hour_dk"]])
        df[name] = lookup.reindex(keys).to_numpy()

    # Døgnets statistik flyttes en dag frem, så den bruges til dagen efter.
    daily = df.groupby("date_dk")["price"].agg(["mean", "min", "max"])
    daily.columns = ["d1_mean", "d1_min", "d1_max"]
    daily.index = [d + timedelta(days=1) for d in daily.index]
    return df.join(daily, on="date_dk")


def features_for_date(prices: pd.Series, day: date) -> pd.DataFrame:
    """FEATURES for alle timer på `day` ud fra priser til og med dagen før."""
    hours = local_hours(day)
    # Alt fra dag D og frem skæres væk her, så det slet ikke kan lække.
    first = local_hours(day - timedelta(days=8))[0]
    known = prices[(prices.index >= first) & (prices.index < hours[0])].dropna()

    yesterday = local_hours(day - timedelta(days=1))
    if not yesterday.isin(known.index).all():
        raise MissingPricesError(f"mangler priser for {day - timedelta(days=1)}")

    future = pd.Series(np.nan, index=hours)
    return build_features(pd.concat([known, future])).loc[hours, FEATURES]


def feature_matrix(frame: pd.DataFrame) -> np.ndarray:
    """Modellens input: float64 i fast kolonnerækkefølge."""
    return frame[FEATURES].to_numpy(dtype="float64")
