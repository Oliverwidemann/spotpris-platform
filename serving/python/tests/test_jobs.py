import json
import shutil
from datetime import date, timedelta
from types import SimpleNamespace

import numpy as np
import pytest
from fastapi.testclient import TestClient

from spotpris_model import train as train_module
from spotpris_model.data import write_prices
from spotpris_model.features import build_features, local_hours
from spotpris_model.train import rows_between, train
from spotpris_serving import cli
from spotpris_serving.app import create_app
from spotpris_serving.files import day_file, days_in, read_json, write_json
from spotpris_serving.jobs import backfill, evaluate_days, predict
from spotpris_serving.predict import Model, load_model
from spotpris_serving.retrain import acceptable, compare, retrain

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
    assert clean["promoted"] == (clean["mae_candidate"] <= clean["mae_current"] * 1.03)

    # Nu har den gældende model set det meste af perioden.
    train(start=date(2025, 1, 1), end=date(2025, 9, 30), root=data_root)
    seen = retrain(data_root, as_of=date(2025, 10, 8))
    assert (seen["compared_with"], seen["mae_current"]) == ("baseline", None)


@pytest.mark.parametrize(("worse_by", "promoted"), [(0.98, True), (1.02, True), (1.04, False)])
def test_retrain_switches_unless_clearly_worse(prices, worse_by, promoted):
    """En gældende model med en MAE, der er præcis kandidatens divideret med `worse_by`."""
    frame = build_features(prices)
    as_of = date(2025, 10, 1)
    candidate = compare(frame, None, as_of)["mae_candidate"]
    actual = rows_between(frame, date(2025, 9, 3), date(2025, 9, 30))["price"].to_numpy()
    estimator = SimpleNamespace(predict=lambda x: actual + candidate / worse_by)
    current = Model(estimator, {"train_end": "2025-08-31"})

    result = compare(frame, current, as_of)

    assert result["mae_candidate"] / result["mae_current"] == pytest.approx(worse_by)
    assert result["promoted"] is promoted


@pytest.mark.parametrize(
    ("candidate", "reference", "expected"),
    [(49.39, 49.91, True), (49.91, 49.39, True), (102.9, 100.0, True), (103.1, 100.0, False)],
)
def test_margin(candidate, reference, expected):
    assert acceptable(candidate, reference) is expected


def test_train_stops_yesterday_by_default(data_root, monkeypatch):
    # Filen går til maj 2026, men "i dag" er 1/10-2025.
    monkeypatch.setattr(train_module, "yesterday", lambda: date(2025, 9, 30))
    train(start=date(2025, 1, 1), root=data_root)
    assert load_model(data_root).train_end == date(2025, 9, 30)


def test_predict_without_date_backfills_missing_days(trained_root, monkeypatch, capsys):
    monkeypatch.setenv("DATA_DIR", str(trained_root))
    monkeypatch.setattr(cli, "tomorrow", lambda: DAY)
    predict(trained_root, DAY - timedelta(days=4))

    cli.main(["predict"])

    filled = [DAY - timedelta(days=n) for n in (3, 2, 1)]
    assert json.loads(capsys.readouterr().out)["backfilled"] == [d.isoformat() for d in filled]
    for day in filled:
        content = read_json(day_file(trained_root, "predictions", day))
        assert (content["backfilled"], content["in_sample"]) == (True, False)
    assert "backfilled" not in read_json(day_file(trained_root, "predictions", DAY))


def test_backfill_is_limited_to_14_unseen_days(trained_root):
    # Ingen tidligere forudsigelse: intet at indhente fra.
    assert backfill(trained_root, DAY) == []
    write_json(day_file(trained_root, "predictions", date(2025, 8, 1)), {})
    assert backfill(trained_root, DAY) == [DAY - timedelta(days=n) for n in range(14, 0, -1)]

    # Modellen er trænet til 31/8, så kun dagene derefter indhentes.
    shutil.rmtree(trained_root / "predictions")
    write_json(day_file(trained_root, "predictions", date(2025, 8, 25)), {})
    assert backfill(trained_root, date(2025, 9, 3)) == [date(2025, 9, 1), date(2025, 9, 2)]


def test_backfill_skips_days_behind_a_gap(trained_root, prices):
    gap = local_hours(DAY - timedelta(days=3))[5]
    write_prices(prices.drop(gap), "DK1", trained_root)
    predict(trained_root, DAY - timedelta(days=4))

    assert backfill(trained_root, DAY) == [DAY - timedelta(days=n) for n in (3, 1)]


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
