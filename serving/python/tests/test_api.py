import json
import re
from datetime import date, timedelta

import anyio.to_thread
import pytest
from fastapi.testclient import TestClient

from spotpris_model.data import prices_path, write_prices
from spotpris_model.features import local_hours
from spotpris_model.train import train
from spotpris_serving import app as app_module
from spotpris_serving.app import create_app
from spotpris_serving.files import day_file, write_json


@pytest.fixture
def client(trained_root):
    return TestClient(create_app(trained_root))


def test_predict_follows_contract(client, prices):
    body = client.get("/predict?date=2025-09-15").json()
    assert list(body) == ["area", "date", "model_version", "in_sample", "hours"]
    assert (body["area"], body["date"]) == ("DK1", "2025-09-15")
    first = body["hours"][0]
    assert list(first) == ["hour_utc", "hour_dk", "price_eur", "baseline_eur"]
    assert (first["hour_utc"], first["hour_dk"]) == ("2025-09-14T22:00:00Z", 0)
    assert first["baseline_eur"] == pytest.approx(prices["2025-09-13T22:00Z"])


def test_in_sample_up_to_and_including_train_end(client):
    def in_sample(day):
        return client.get(f"/predict?date={day}").json()["in_sample"]

    # Modellen i fixturen er trænet til og med 31/8.
    assert in_sample("2025-08-31") is True
    assert in_sample("2025-09-01") is False


@pytest.mark.parametrize(
    ("day", "hours"), [("2025-10-26", 25), ("2026-03-29", 23), ("2025-12-01", 24)]
)
def test_clock_changes(client, day, hours):
    body = client.get(f"/predict?date={day}").json()
    assert len(body["hours"]) == hours


def test_missing_hour_gives_null_baseline(client):
    body = client.get("/predict?date=2026-03-30").json()
    assert [h["hour_dk"] for h in body["hours"] if h["baseline_eur"] is None] == [2]


def test_default_date_is_tomorrow(client, monkeypatch):
    monkeypatch.setattr(app_module, "tomorrow", lambda: date(2025, 9, 15))
    assert client.get("/predict").json()["date"] == "2025-09-15"


@pytest.mark.parametrize(
    "text", ["", "i-morgen", "2025-13-01", "2025-02-30", "20250915", "2025-W38-1", "9999-12-31"]
)
def test_invalid_date_is_400(client, text):
    response = client.get("/predict", params={"date": text})
    assert response.status_code == 400
    assert list(response.json()) == ["error"]


def test_missing_prices_is_404(client):
    response = client.get("/predict?date=2027-01-01")
    assert response.status_code == 404
    assert "2026-12-31" in response.json()["error"]


def test_without_model_is_503(data_root):
    client = TestClient(create_app(data_root))
    assert client.get("/predict?date=2025-09-15").status_code == 503
    assert client.get("/ready").status_code == 503
    assert client.get("/health").status_code == 200


def test_without_prices(trained_root):
    prices_path("DK1", trained_root).unlink()
    client = TestClient(create_app(trained_root))
    assert client.get("/ready").status_code == 503
    assert client.get("/predict?date=2025-09-15").status_code == 404
    assert client.get("/metrics").status_code == 200


def test_unknown_path_uses_contract_error_format(client):
    response = client.get("/findes-ikke")
    assert (response.status_code, list(response.json())) == (404, ["error"])


def test_route_label_is_bounded(client):
    for i in range(20):
        client.get(f"/scanner/{i}")
    client.get("/predict/")
    client.get("/health")
    text = client.get("/metrics").text
    assert 'http_requests_total{route="other",status="404"} 21.0' in text
    assert "scanner" not in text
    assert 'http_request_duration_seconds_count{route="/health"} 1.0' in text


def test_mae_is_weighted_by_hours_per_window(trained_root, prices):
    def evaluation(day, mae, hours):
        content = {"date": day.isoformat(), "mae_model": mae, "mae_baseline": 2 * mae}
        write_json(day_file(trained_root, "evaluations", day), content | {"hours": hours})

    last = date(2025, 10, 31)
    evaluation(last, 10.0, 24)
    evaluation(last - timedelta(days=6), 20.0, 72)  # sidste dag i 7d-vinduet
    evaluation(last - timedelta(days=7), 50.0, 96)  # kun i 30d
    evaluation(last - timedelta(days=30), 999.0, 24)  # uden for begge
    text = TestClient(create_app(trained_root)).get("/metrics").text

    assert 'model_mae_eur{window="7d"} 17.5' in text
    assert 'baseline_mae_eur{window="7d"} 35.0' in text
    assert 'model_mae_eur{window="30d"} 33.75' in text
    latest = re.search(r"^latest_price_timestamp_seconds (\S+)$", text, re.MULTILINE)
    assert float(latest[1]) == prices.index[-1].timestamp()


def test_no_evaluations_means_no_mae_series(client):
    assert "model_mae_eur{" not in client.get("/metrics").text


def test_reloads_new_model(client, trained_root):
    before = client.get("/predict?date=2025-10-15").json()["model_version"]
    new = train(start=date(2025, 1, 1), end=date(2025, 9, 30), root=trained_root)
    after = client.get("/predict?date=2025-10-15").json()["model_version"]
    assert after == new.name != before


def test_reloads_new_prices(trained_root, prices):
    day = date(2025, 9, 15)
    write_prices(
        prices[prices.index < local_hours(day - timedelta(days=1))[0]], "DK1", trained_root
    )
    client = TestClient(create_app(trained_root))
    assert client.get(f"/predict?date={day}").status_code == 404
    write_prices(prices, "DK1", trained_root)
    assert client.get(f"/predict?date={day}").status_code == 200


@pytest.mark.parametrize("broken", ["pointer", "version", "prices"])
def test_keeps_last_good_data_during_a_bad_swap(client, trained_root, broken):
    before = client.get("/predict?date=2025-09-15").json()
    pointer = trained_root / "models" / "current.json"
    if broken == "pointer":
        pointer.write_text("{halv")
    elif broken == "version":
        pointer.write_text(json.dumps({"version": "findes-ikke"}))
    else:
        prices_path("DK1", trained_root).write_bytes(b"ikke parquet")
    response = client.get("/predict?date=2025-09-15")
    assert (response.status_code, response.json()) == (200, before)
    assert client.get("/ready").status_code == 200


def test_keeps_data_when_files_disappear(client, trained_root):
    assert client.get("/ready").status_code == 200
    (trained_root / "models" / "current.json").unlink()
    prices_path("DK1", trained_root).unlink()
    assert client.get("/predict?date=2025-09-15").status_code == 200


def test_unexpected_error_is_500_and_counted(client, monkeypatch):
    def boom(*args):
        raise RuntimeError("uventet")

    monkeypatch.setattr(app_module, "predict_day", boom)
    response = client.get("/predict?date=2025-09-15")
    assert (response.status_code, response.json()) == (500, {"error": "intern fejl"})
    assert 'route="/predict",status="500"' in client.get("/metrics").text


@pytest.mark.parametrize(("value", "expected"), [(None, 1), ("5", 5)])
def test_thread_pool_is_limited(trained_root, monkeypatch, value, expected):
    if value is None:
        monkeypatch.delenv("SPOTPRIS_THREADS", raising=False)
    else:
        monkeypatch.setenv("SPOTPRIS_THREADS", value)
    app = create_app(trained_root)

    @app.get("/limit")
    async def limit():
        return anyio.to_thread.current_default_thread_limiter().total_tokens

    with TestClient(app) as client:  # `with` kører lifespan
        assert client.get("/limit").json() == expected


def test_thread_pool_rejects_zero(trained_root, monkeypatch):
    monkeypatch.setenv("SPOTPRIS_THREADS", "0")
    with pytest.raises(ValueError):
        create_app(trained_root)
