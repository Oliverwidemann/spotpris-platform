from datetime import date, timedelta

import numpy as np
import pytest
from fastapi.testclient import TestClient

from spotpris_model.data import write_prices
from spotpris_model.features import local_hours
from spotpris_model.train import train
from spotpris_serving import cli
from spotpris_serving.app import create_app
from spotpris_serving.files import day_file, days_in, read_json
from spotpris_serving.jobs import evaluate_days, predict
from spotpris_serving.predict import load_model
from spotpris_serving.retrain import retrain

DAY = date(2025, 9, 15)


def test_predict_job_writes_same_content_as_api(trained_root):
    path = predict(trained_root, DAY)
    api = TestClient(create_app(trained_root)).get(f"/predict?date={DAY}").json()
    assert path == trained_root / "predictions" / "DK1" / "2025-09-15.json"
    assert read_json(path) == api


def test_existing_prediction_needs_force(trained_root):
    path = predict(trained_root, DAY)
    first = read_json(path)
    evaluate_days(trained_root)
    new = train(start=date(2025, 1, 1), end=date(2025, 8, 15), root=trained_root)

    assert predict(trained_root, DAY) is None
    assert read_json(path) == first
    assert predict(trained_root, DAY, force=True) == path
    assert read_json(path)["model_version"] == new.name
    # Den gamle evaluering passer ikke til den nye forudsigelse.
    assert not day_file(trained_root, "evaluations", DAY).exists()


def test_predict_refuses_model_trained_on_the_day(trained_root):
    with pytest.raises(ValueError, match="trænet"):
        predict(trained_root, date(2025, 8, 31))


def test_evaluate_waits_for_prices(trained_root, prices):
    write_prices(prices[prices.index < local_hours(DAY)[5]], "DK1", trained_root)
    predict(trained_root, DAY)
    assert evaluate_days(trained_root) == []

    write_prices(prices, "DK1", trained_root)
    (result,) = evaluate_days(trained_root)
    hours = read_json(day_file(trained_root, "predictions", DAY))["hours"]
    actual = prices[local_hours(DAY)].to_numpy()
    assert result["hours"] == 24
    assert result["mae_model"] == pytest.approx(
        np.abs(actual - [h["price_eur"] for h in hours]).mean()
    )
    assert result["mae_baseline"] == pytest.approx(
        np.abs(actual - [h["baseline_eur"] for h in hours]).mean()
    )
    assert read_json(day_file(trained_root, "evaluations", DAY)) == result
    assert evaluate_days(trained_root) == []  # allerede evalueret


@pytest.mark.parametrize(
    ("day", "hours"),
    [(date(2025, 10, 26), 25), (date(2026, 3, 29), 23), (date(2026, 3, 30), 23)],
)
def test_evaluate_around_clock_changes(trained_root, day, hours):
    predict(trained_root, day)
    (result,) = evaluate_days(trained_root)
    assert result["hours"] == hours  # 30/3 mangler baseline for kl. 02


def test_retrain_without_model_promotes(data_root):
    result = retrain(data_root, as_of=date(2025, 10, 1))
    assert (result["promoted"], result["compared_with"]) == (True, "none")
    model = load_model(data_root)
    assert model.version == result["version"]
    assert model.train_end == date(2025, 9, 30)
    assert model.meta["metrics"]["holdout"]["window_start"] == "2025-09-03"


def test_retrain_compares_with_current_only_on_unseen_days(data_root):
    train(start=date(2025, 1, 1), end=date(2025, 8, 31), root=data_root)
    clean = retrain(data_root, as_of=date(2025, 10, 1))
    assert clean["compared_with"] == "current"
    assert clean["promoted"] == (clean["mae_candidate"] <= clean["mae_current"])

    # Nu har den gældende model set det meste af perioden.
    train(start=date(2025, 1, 1), end=date(2025, 9, 30), root=data_root)
    seen = retrain(data_root, as_of=date(2025, 10, 8))
    assert (seen["compared_with"], seen["mae_current"]) == ("baseline", None)


def test_retrain_keeps_current_when_candidate_is_worse(data_root, prices):
    train(start=date(2025, 1, 1), end=date(2025, 8, 31), root=data_root)
    before = load_model(data_root).version
    # Vend prismønstret i ugerne før perioden, så kandidaten lærer noget forkert.
    changed = prices.copy()
    bad = (changed.index >= "2025-05-01") & (changed.index < local_hours(date(2025, 9, 3))[0])
    changed[bad] = -changed[bad] * 5
    result = retrain(data_root, as_of=date(2025, 10, 1), prices=changed)
    assert result["mae_candidate"] > result["mae_current"]
    assert (result["promoted"], result["version"]) == (False, None)
    assert load_model(data_root).version == before


def test_retrain_requires_yesterday(data_root, prices):
    short = prices[prices.index < local_hours(date(2025, 9, 30))[3]]
    with pytest.raises(ValueError, match="2025-09-30"):
        retrain(data_root, as_of=date(2025, 10, 1), prices=short)


def test_cli(trained_root, monkeypatch, capsys):
    monkeypatch.setenv("DATA_DIR", str(trained_root))
    cli.main(["predict", "--date", "2025-09-15"])
    cli.main(["evaluate-day"])
    assert days_in(trained_root, "evaluations") == [DAY]
    assert '"written": true' in capsys.readouterr().out
    with pytest.raises(SystemExit) as failure:
        cli.main(["predict", "--date", str(DAY + timedelta(days=900))])
    assert failure.value.code == 1
