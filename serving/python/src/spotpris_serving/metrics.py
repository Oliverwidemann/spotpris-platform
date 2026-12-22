"""Prometheus-målinger. MAE og seneste pris aflæses fra filerne ved hver skrabning."""

import logging
from datetime import timedelta
from pathlib import Path

from prometheus_client import CollectorRegistry, Counter, Histogram, ProcessCollector
from prometheus_client.core import GaugeMetricFamily

from spotpris_serving.files import day_file, days_in, read_json
from spotpris_serving.store import Store

WINDOWS = {"7d": 7, "30d": 30}
BUCKETS = (0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5)

log = logging.getLogger(__name__)


def rolling_mae(root: Path) -> dict[str, tuple[float, float]]:
    """(model, baseline) pr. vindue, vægtet efter timer.

    Vinduet slutter ved den seneste evaluering, ikke i dag, så et replay også kan aflæses.
    """
    days = days_in(root, "evaluations")
    if not days:
        return {}
    since = days[-1] - timedelta(days=max(WINDOWS.values()))
    evaluations = {}
    for day in (d for d in days if d > since):
        try:
            evaluations[day] = read_json(day_file(root, "evaluations", day))
        except (OSError, ValueError):
            log.warning("springer ulæselig evaluering over: %s", day)

    result = {}
    for window, length in WINDOWS.items():
        rows = [e for d, e in evaluations.items() if d > days[-1] - timedelta(days=length)]
        hours = sum(e["hours"] for e in rows)
        if hours:
            result[window] = tuple(
                sum(e[key] * e["hours"] for e in rows) / hours
                for key in ("mae_model", "mae_baseline")
            )
    return result


class DataCollector:
    """Uden data udelades serien, så en alarm ikke læser et opdigtet nul."""

    def __init__(self, store: Store):
        self.store = store

    def collect(self):
        model = GaugeMetricFamily("model_mae_eur", "Modellens MAE i EUR/MWh", labels=["window"])
        baseline = GaugeMetricFamily(
            "baseline_mae_eur", "MAE for samme pris som i går", labels=["window"]
        )
        for window, (mae_model, mae_baseline) in rolling_mae(self.store.root).items():
            model.add_metric([window], mae_model)
            baseline.add_metric([window], mae_baseline)
        yield model
        yield baseline

        latest = GaugeMetricFamily(
            "latest_price_timestamp_seconds", "Start på den seneste time med en pris"
        )
        prices = self.store.prices()
        if prices is not None and len(prices):
            latest.add_metric([], prices.index[-1].timestamp())
        yield latest


class Metrics:
    def __init__(self, store: Store):
        self.registry = CollectorRegistry()
        self.requests = Counter(
            "http_requests_total", "Antal kald", ["route", "status"], registry=self.registry
        )
        self.duration = Histogram(
            "http_request_duration_seconds",
            "Svartid",
            ["route"],
            buckets=BUCKETS,
            registry=self.registry,
        )
        ProcessCollector(registry=self.registry)
        self.registry.register(DataCollector(store))

    def observe(self, route: str, status: int, seconds: float) -> None:
        self.requests.labels(route, str(status)).inc()
        self.duration.labels(route).observe(seconds)
