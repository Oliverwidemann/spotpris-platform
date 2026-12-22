"""Læs og skriv priser i kontraktens parquet-format."""

import argparse
import os
import tempfile
from collections.abc import Callable
from pathlib import Path

import pandas as pd
import pyarrow as pa
import pyarrow.parquet as pq

# Kvartererne har højst 6 decimaler, så et gennemsnit af fire har højst 8.
PRICE_DECIMALS = 8
SCHEMA = pa.schema([("hour_utc", pa.timestamp("us", tz="UTC")), ("price_eur", pa.float64())])


def data_dir() -> Path:
    return Path(os.environ.get("DATA_DIR", "data"))


def prices_path(area: str = "DK1", root: Path | None = None) -> Path:
    return (root or data_dir()) / "prices" / f"{area}.parquet"


def atomic_write(path: Path, write: Callable[[Path], object]) -> None:
    """Skriv til en midlertidig fil i samme mappe og omdøb, så læsere aldrig ser en halv fil."""
    path.parent.mkdir(parents=True, exist_ok=True)
    handle, name = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    os.close(handle)
    tmp = Path(name)
    try:
        write(tmp)
        tmp.chmod(0o644)  # mkstemp giver 0600, men andre containere skal kunne læse
        os.replace(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)


def read_prices(area: str = "DK1", root: Path | None = None) -> pd.Series:
    table = pq.read_table(prices_path(area, root), columns=SCHEMA.names)
    frame = table.to_pandas()
    index = pd.DatetimeIndex(frame["hour_utc"]).tz_convert("UTC").rename("hour_utc")
    return pd.Series(frame["price_eur"].to_numpy(), index=index, name="price_eur")


def write_prices(prices: pd.Series, area: str = "DK1", root: Path | None = None) -> Path:
    prices = prices.dropna().sort_index()
    if prices.index.has_duplicates:
        raise ValueError("dubletter i priserne")
    table = pa.table(
        {
            "hour_utc": pa.array(prices.index, type=SCHEMA.field("hour_utc").type),
            "price_eur": pa.array(prices.to_numpy(dtype="float64")),
        },
        schema=SCHEMA,
    )
    path = prices_path(area, root)
    atomic_write(path, lambda tmp: pq.write_table(table, tmp))
    return path


def hourly_from_records(elspot: pd.DataFrame, dayahead: pd.DataFrame) -> pd.Series:
    """Sæt Elspotprices (timer) og DayAheadPrices (kvarterer) sammen til én timeserie."""
    old = elspot.set_index(pd.to_datetime(elspot["HourUTC"], utc=True))["SpotPriceEUR"]
    quarter = pd.to_datetime(dayahead["TimeUTC"], utc=True)
    new = dayahead["DayAheadPriceEUR"].groupby(quarter.dt.floor("h")).mean()
    # Samme afrunding som i rust/ingest, så de to veje giver bit-ens priser.
    new = new.round(PRICE_DECIMALS)
    prices = pd.concat([old, new]).sort_index()
    prices.index.name = "hour_utc"
    return prices.rename("price_eur")


def import_e3(source: Path, area: str = "DK1", root: Path | None = None) -> Path:
    elspot = pd.read_csv(source / "elspot.csv", usecols=["HourUTC", "SpotPriceEUR"])
    dayahead = pd.read_csv(source / "dayahead.csv", usecols=["TimeUTC", "DayAheadPriceEUR"])
    return write_prices(hourly_from_records(elspot, dayahead), area, root)


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="spotpris_model.data")
    commands = parser.add_subparsers(dest="command", required=True)
    importer = commands.add_parser("import-e3", help="konvertér E3-CSV til parquet i $DATA_DIR")
    importer.add_argument("--from", dest="source", type=Path, required=True)
    args = parser.parse_args(argv)
    path = import_e3(args.source)
    print(f"skrev {len(read_prices())} timer til {path}")


if __name__ == "__main__":
    main()
