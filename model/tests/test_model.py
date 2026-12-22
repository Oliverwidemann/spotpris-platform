import json
from datetime import date
from pathlib import Path

import joblib
import numpy as np

from spotpris_model.data import read_prices
from spotpris_model.evaluate import evaluate
from spotpris_model.export import predict_json, to_json
from spotpris_model.features import FEATURES, build_features, feature_matrix
from spotpris_model.train import PARAMS, new_model, train

FIXTURES = Path(__file__).resolve().parents[2] / "fixtures" / "model"


def test_export_matches_sklearn_also_with_nan(prices):
    frame = build_features(prices).dropna()
    x, y = feature_matrix(frame), frame["price"].to_numpy()
    model = new_model().fit(x, y)
    exported = json.loads(json.dumps(to_json(model), allow_nan=False))

    rng = np.random.default_rng(3)
    with_nan = x[:500].copy()
    with_nan[rng.random(with_nan.shape) < 0.2] = np.nan
    with_nan[0] = np.nan
    for sample in (x[:500], with_nan):
        assert np.abs(predict_json(exported, sample) - model.predict(sample)).max() < 1e-9


def test_export_matches_sklearn_when_trained_with_nan():
    cases = json.loads((FIXTURES / "cases.json").read_text())["cases"]
    model = json.loads((FIXTURES / "model.json").read_text())
    x = np.array([c["features"] for c in cases], dtype="float64")
    expected = np.array([c["prediction"] for c in cases])
    assert np.isnan(x).any()
    assert np.abs(predict_json(model, x) - expected).max() < 1e-9


def test_fixed_hyperparameters():
    params = new_model().get_params()
    assert params["early_stopping"] is False
    assert params["random_state"] == 42
    assert (params["max_iter"], params["max_leaf_nodes"]) == (247, 29)
    assert PARAMS["loss"] == "absolute_error"


def test_train_writes_version_and_current(data_root):
    first = train(start=date(2025, 2, 1), end=date(2025, 12, 31), root=data_root)
    second = train(start=date(2025, 2, 1), end=date(2025, 12, 31), root=data_root)
    current = data_root / "models" / "current"

    assert first != second and first.is_dir()
    assert current.resolve() == second.resolve()
    meta = json.loads((current / "meta.json").read_text())
    assert meta["version"] == second.name
    assert meta["features"] == FEATURES
    assert (meta["train_start"], meta["train_end"]) == ("2025-02-01", "2025-12-31")

    model = joblib.load(current / "model.joblib")
    exported = json.loads((current / "model.json").read_text())
    x = feature_matrix(build_features(read_prices("DK1", data_root)).iloc[:200])
    assert np.abs(predict_json(exported, x) - model.predict(x)).max() < 1e-9

    result = evaluate(date(2026, 1, 1), date(2026, 4, 30), root=data_root)
    assert result["hours"] > 2800
    assert not result["overlaps_training"]
    assert result["mae_model"] < result["mae_baseline"]
