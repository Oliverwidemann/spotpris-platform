import pandas as pd
import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from spotpris_model.data import (
    hourly_from_records,
    import_e3,
    prices_path,
    read_prices,
    write_prices,
)


def test_parquet_follows_contract(data_root, prices):
    schema = pq.read_schema(prices_path("DK1", data_root))
    assert schema.names == ["hour_utc", "price_eur"]
    assert schema.field("hour_utc").type == pa.timestamp("us", tz="UTC")
    assert schema.field("price_eur").type == pa.float64()
    pd.testing.assert_series_equal(
        read_prices("DK1", data_root), prices, check_names=False, check_freq=False
    )


def test_duplicates_are_rejected(tmp_path, prices):
    with pytest.raises(ValueError):
        write_prices(pd.concat([prices, prices.iloc[:1]]), "DK1", tmp_path)


def test_import_e3_averages_quarters(tmp_path):
    # Rå filer har nyeste først.
    (tmp_path / "elspot.csv").write_text(
        "HourUTC,HourDK,PriceArea,SpotPriceDKK,SpotPriceEUR\n2025-09-30T21:00:00,x,DK1,0,92.5\n"
    )
    rows = "".join(f"2025-09-30T22:{m:02d}:00,x,DK1,{p},0\n" for m, p in [(45, 40), (30, 30)])
    rows += "".join(f"2025-09-30T22:{m:02d}:00,x,DK1,{p},0\n" for m, p in [(15, 20), (0, 10)])
    (tmp_path / "dayahead.csv").write_text(
        "TimeUTC,TimeDK,PriceArea,DayAheadPriceEUR,DayAheadPriceDKK\n" + rows
    )
    import_e3(tmp_path, root=tmp_path / "out")
    result = read_prices("DK1", tmp_path / "out")
    assert list(result) == [92.5, 25.0]
    assert result.index[1] == pd.Timestamp("2025-09-30T22:00Z")


def test_averages_are_rounded_like_rust():
    elspot = pd.DataFrame({"HourUTC": ["2025-09-30T21:00:00"], "SpotPriceEUR": [92.540001]})
    values = [134.229996, 144.259995, 159.839996, 0.000001]
    times = [f"2025-09-30T22:{m:02d}:00" for m in (0, 15, 30, 45)]
    dayahead = pd.DataFrame({"TimeUTC": times, "DayAheadPriceEUR": values})
    assert hourly_from_records(elspot, dayahead).iloc[1] == 109.582497
