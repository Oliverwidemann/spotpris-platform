import shutil
from datetime import date, timedelta

import pytest

from spotpris_model.data import write_prices
from spotpris_model.features import local_hours
from spotpris_serving import jobs
from spotpris_serving.files import day_file, days_in, read_json
from spotpris_serving.replay import replay

START, END = date(2025, 10, 1), date(2025, 11, 5)
CUT = date(2025, 10, 20)


def hours_of(root, day):
    return read_json(day_file(root, "predictions", day))["hours"]


def test_replay_writes_every_day_and_retrains_monthly(trained_root):
    result = replay(trained_root, START, END)
    assert result["predictions"] == result["evaluations"] == 36
    assert [r["as_of"] for r in result["retrains"]] == ["2025-11-01"]
    assert days_in(trained_root, "predictions") == days_in(trained_root, "evaluations")

    again = replay(trained_root, START, END)
    assert again == {"predictions": 0, "evaluations": 0, "retrains": []}


def test_replay_only_passes_earlier_prices(trained_root, monkeypatch):
    seen = {}
    original = jobs.predict_day

    def spy(model, prices, day):
        seen[day] = (prices.index[-1], model.train_end)
        return original(model, prices, day)

    monkeypatch.setattr(jobs, "predict_day", spy)
    replay(trained_root, START, END)
    assert len(seen) == 36
    for day, (latest_price, train_end) in seen.items():
        assert latest_price < local_hours(day)[0]
        assert train_end < day


def test_replay_does_not_leak(trained_root, tmp_path_factory, prices):
    """Ændres priserne fra CUT og frem, må intet til og med CUT ændre sig."""
    changed_root = tmp_path_factory.mktemp("changed")
    shutil.copytree(trained_root, changed_root, dirs_exist_ok=True)
    changed = prices.copy()
    changed[changed.index >= local_hours(CUT)[0]] += 500
    write_prices(changed, "DK1", changed_root)

    replay(trained_root, START, END)
    replay(changed_root, START, END)

    day = START
    while day <= CUT:
        assert hours_of(trained_root, day) == hours_of(changed_root, day), day
        day += timedelta(days=1)
    # Kontrol af testen selv: efter CUT skal ændringen kunne ses.
    after = CUT + timedelta(days=1)
    assert hours_of(trained_root, after) != hours_of(changed_root, after)


def test_replay_refuses_a_model_from_the_future(trained_root):
    with pytest.raises(ValueError, match="trænet"):
        replay(trained_root, date(2025, 8, 1), date(2025, 8, 5))


def test_replay_trains_a_model_if_none(data_root):
    result = replay(data_root, START, START + timedelta(days=2))
    assert result["predictions"] == 3
