"""Starter Python- og Rust-serveren på den samme DATA_DIR og sammenligner deres svar.

Kør fra roden (DATA_DIR skal have priser og en trænet model):

    DATA_DIR=data uv run python scripts/parity.py

Afslutter med fejlkode, hvis der er en forskel.
"""

import http.client
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from datetime import date, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TOLERANCE = 1e-6
FIRST_DATE = date(2019, 1, 1)  # historikkens start; de første dage giver 404 i begge

# (metode, sti) for de svar, hvor fejlene skal være ens.
ERROR_CASES = [
    ("GET", "/predict?date="),
    ("GET", "/predict?date"),
    ("GET", "/predict?date=i-morgen"),
    ("GET", "/predict?date=2025-13-01"),
    ("GET", "/predict?date=2025-02-30"),
    ("GET", "/predict?date=20250915"),
    ("GET", "/predict?date=2025-W38-1"),
    ("GET", "/predict?date=2025-9-15"),
    ("GET", "/predict?date=%202025-09-15"),
    ("GET", "/predict?date=2025-09-15+"),
    ("GET", "/predict?date=%ff"),
    ("GET", "/predict?date=1899-12-31"),
    ("GET", "/predict?date=2201-01-01"),
    ("GET", "/predict?date=9999-12-31"),
    ("GET", "/predict?date=1900-01-01"),
    ("GET", "/predict?date=2200-12-31"),
    ("GET", "/predict?date=2025-09-15&date=x"),
    ("GET", "/predict?date=x&date=2025-09-15"),
    ("GET", "/predict?andet=1&date=2025-09-15"),
    ("GET", "/predict"),
    ("GET", "/health"),
    ("GET", "/ready"),
    ("GET", "/"),
    ("GET", "/predict/"),
    ("GET", "/findes-ikke"),
    ("POST", "/predict"),
    ("PUT", "/health"),
    ("DELETE", "/ready"),
    ("OPTIONS", "/metrics"),
    ("HEAD", "/predict"),
    ("HEAD", "/health"),
    ("HEAD", "/findes-ikke"),
]


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Server:
    def __init__(self, name: str, command: list[str], port: int, data_dir: Path):
        env = os.environ | {"DATA_DIR": str(data_dir), "OMP_NUM_THREADS": "1"}
        self.name = name
        self.port = port
        self.log = tempfile.TemporaryFile("w+")  # noqa: SIM115 (lever med serveren)
        self.process = subprocess.Popen(command, env=env, stdout=self.log, stderr=self.log)
        for _ in range(300):
            try:
                if self.call("GET", "/health")[0] == 200:
                    return
            except OSError:
                time.sleep(0.1)
        self.log.seek(0)
        raise RuntimeError(f"{name}-serveren startede ikke:\n{self.log.read()}")

    def call(self, method: str, path: str) -> tuple[int, str, bytes]:
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        try:
            connection.request(method, path)
            response = connection.getresponse()
            return response.status, response.getheader("content-type", ""), response.read()
        finally:
            connection.close()

    def stop(self) -> int:
        self.process.terminate()  # SIGTERM, som Kubernetes
        return self.process.wait(timeout=15)


def start_both(data_dir: Path) -> tuple[Server, Server]:
    python_port, rust_port = free_port(), free_port()
    python = [str(Path(sys.executable).parent / "spotpris"), "serve", "--host", "127.0.0.1"]
    rust = [str(ROOT / "target/release/spotpris-server"), "--listen", f"127.0.0.1:{rust_port}"]
    return (
        Server("python", [*python, "--port", str(python_port)], python_port, data_dir),
        Server("rust", rust, rust_port, data_dir),
    )


class Comparison:
    def __init__(self):
        self.differences: list[str] = []
        self.calls = 0
        self.statuses: dict[int, int] = {}
        self.numbers = 0
        self.max_deviation = 0.0
        self.dates_by_hours: dict[int, int] = {}

    def values(self, where: str, a: object, b: object) -> None:
        """Ens struktur, nøglerækkefølge og typer; decimaltal må afvige med under TOLERANCE."""
        if type(a) is not type(b):
            self.differences.append(f"{where}: {a!r} mod {b!r}")
        elif isinstance(a, dict):
            if list(a) != list(b):
                self.differences.append(f"{where}: felter {list(a)} mod {list(b)}")
                return
            for key in a:
                self.values(f"{where}.{key}", a[key], b[key])
        elif isinstance(a, list):
            if len(a) != len(b):
                self.differences.append(f"{where}: {len(a)} mod {len(b)} elementer")
                return
            for i, (x, y) in enumerate(zip(a, b, strict=True)):
                self.values(f"{where}[{i}]", x, y)
        elif isinstance(a, float):
            self.numbers += 1
            self.max_deviation = max(self.max_deviation, abs(a - b))
            if not abs(a - b) < TOLERANCE:
                self.differences.append(f"{where}: {a} mod {b}")
        elif a != b:
            self.differences.append(f"{where}: {a!r} mod {b!r}")

    def call(self, servers: tuple[Server, Server], method: str, path: str) -> None:
        where = f"{method} {path}"
        (status_a, type_a, body_a), (status_b, type_b, body_b) = (
            server.call(method, path) for server in servers
        )
        self.calls += 1
        self.statuses[status_a] = self.statuses.get(status_a, 0) + 1
        if status_a != status_b:
            self.differences.append(
                f"{where}: status {status_a} mod {status_b} ({body_a[:80]!r} mod {body_b[:80]!r})"
            )
            return
        if type_a != type_b:
            self.differences.append(f"{where}: content-type {type_a!r} mod {type_b!r}")
        if not body_a and not body_b:
            return
        a, b = json.loads(body_a), json.loads(body_b)
        self.values(where, a, b)
        if status_a == 200 and "hours" in a:
            count = len(a["hours"])
            self.dates_by_hours[count] = self.dates_by_hours.get(count, 0) + 1


def metric_names(server: Server) -> set[str]:
    """Navn og labels uden værdier. `_created` er prometheus_client-specifikke ekstraserier."""
    names = set()
    for line in server.call("GET", "/metrics")[2].decode().splitlines():
        if line.startswith("#"):
            continue
        series = line.rsplit(" ", 1)[0]
        name, _, labels = series.partition("{")
        # Rækkefølgen af labels er uden betydning. Python skriver le="1.0", Rust le="1".
        pairs = sorted(labels.rstrip("}").replace('.0"', '"').split(",")) if labels else []
        if not name.endswith("_created"):
            names.add(f"{name}{{{','.join(pairs)}}}")
    return names


def check_errors_without_data(comparison: Comparison, data_dir: Path) -> None:
    """Tom mappe, kun priser og kun model."""
    with tempfile.TemporaryDirectory() as temp:
        for name, parts in (("tom", []), ("kun-priser", ["prices"]), ("kun-model", ["models"])):
            folder = Path(temp) / name
            folder.mkdir()
            for part in parts:
                shutil.copytree(data_dir / part, folder / part)
            servers = start_both(folder)
            try:
                for path in ("/predict?date=2025-09-15", "/predict?date=x", "/ready", "/health"):
                    comparison.call(servers, "GET", path)
            finally:
                for server in servers:
                    server.stop()


def main() -> None:
    data_dir = Path(os.environ.get("DATA_DIR", "data")).resolve()
    if not (data_dir / "models" / "current.json").exists():
        sys.exit(f"ingen model i {data_dir}; kør `uv run python -m spotpris_model.train` først")
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "-p", "spotpris-server"], cwd=ROOT, check=True
    )

    comparison = Comparison()
    servers = start_both(data_dir)
    try:
        # Alle datoer: så er alle skift mellem sommer- og vintertid og alle helligdage med.
        day, last = FIRST_DATE, date.today() + timedelta(days=5)
        while day <= last:
            comparison.call(servers, "GET", f"/predict?date={day}")
            day += timedelta(days=1)
        for method, path in ERROR_CASES:
            comparison.call(servers, method, path)

        python_names, rust_names = (metric_names(server) for server in servers)
        only_python = sorted(python_names - rust_names)
        only_rust = sorted(rust_names - python_names)
    finally:
        exit_codes = {server.name: server.stop() for server in servers}
    check_errors_without_data(comparison, data_dir)

    print(f"kald sammenlignet:  {comparison.calls}")
    print(f"statuskoder:        {dict(sorted(comparison.statuses.items()))}")
    print(f"døgn pr. timeantal: {dict(sorted(comparison.dates_by_hours.items()))}")
    print(f"decimaltal:         {comparison.numbers}, største afvigelse {comparison.max_deviation}")
    print(f"serier kun i Python: {only_python}")
    print(f"serier kun i Rust:   {only_rust}")
    print(f"exitkoder efter SIGTERM: {exit_codes}")
    print(f"forskelle:          {len(comparison.differences)}")
    for line in comparison.differences[:40]:
        print(f"  {line}")
    if comparison.differences:
        sys.exit(1)


if __name__ == "__main__":
    main()
