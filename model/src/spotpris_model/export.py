"""Eksport af træerne til model.json, som Rust kan evaluere uden scikit-learn."""

import sys

import numpy as np
from sklearn.ensemble import HistGradientBoostingRegressor

from spotpris_model.features import FEATURES


def _node(node: np.void) -> dict:
    leaf = bool(node["is_leaf"])
    threshold = 0.0 if leaf else float(node["num_threshold"])
    # +inf betyder "alle tal til venstre" og findes ikke i JSON; største float gør det samme.
    threshold = min(threshold, sys.float_info.max)
    return {
        "is_leaf": leaf,
        "feature": 0 if leaf else int(node["feature_idx"]),
        "threshold": threshold,
        "left": 0 if leaf else int(node["left"]),
        "right": 0 if leaf else int(node["right"]),
        "missing_left": False if leaf else bool(node["missing_go_to_left"]),
        "value": float(node["value"]) if leaf else 0.0,
    }


def to_json(model: HistGradientBoostingRegressor) -> dict:
    """Bruger sklearns interne træer; derfor er versionen låst, og eksporten testes."""
    if model.n_features_in_ != len(FEATURES):
        raise ValueError(f"modellen skal have {len(FEATURES)} features")
    if model.loss not in ("squared_error", "absolute_error"):
        raise ValueError(f"loss {model.loss!r} kræver en link-funktion og understøttes ikke")
    return {
        "format_version": 1,
        "features": list(FEATURES),
        "baseline": float(np.ravel(model._baseline_prediction)[0]),
        "trees": [[_node(n) for n in predictors[0].nodes] for predictors in model._predictors],
    }


def predict_json(model: dict, features: np.ndarray) -> np.ndarray:
    """Referenceevaluering af model.json, række for række."""
    result = []
    for row in np.asarray(features, dtype="float64"):
        total = model["baseline"]
        for tree in model["trees"]:
            node = tree[0]
            while not node["is_leaf"]:
                x = row[node["feature"]]
                left = node["missing_left"] if np.isnan(x) else x <= node["threshold"]
                node = tree[node["left"] if left else node["right"]]
            total += node["value"]
        result.append(total)
    return np.array(result)
