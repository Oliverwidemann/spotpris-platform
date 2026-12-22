"""Måler Rust- og Python-serveren under de samme grænser og på de samme data.

Kræver Docker. Kør fra roden:

    DATA_DIR=data uv run python bench/run.py

Lastgeneratoren (oha) kører i en container på samme Docker-netværk som serveren, så
målingen ikke går gennem Docker Desktops port-videresendelse. Rå tal gemmes i
bench/resultater/<tidspunkt>/. Metode og forbehold står i docs/benchmark.md.
"""

import argparse
import http.client
import json
import os
import platform
import statistics
import subprocess
import threading
import time
from datetime import UTC, datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OHA = "ghcr.io/hatoo/oha@sha256:9e8cd7468794d692acda410de42738aa1d2fa0268a5c56d1d58581874ee2b0eb"
NETWORK = "spotpris-bench"
NAME = "spotpris-bench-server"
VOLUME = "spotpris-bench-data"
IMAGES = {
    "rust": ("spotpris-server:bench", "rust/server/Dockerfile"),
    "python": ("spotpris-serving:bench", "serving/python/Dockerfile"),
}
# Det, der måles: navn, overskrift, image og ekstra argumenter til `docker run` før og efter imaget.
SINGLE_THREAD = [
    "--entrypoint",
    "python",
    "-v",
    f"{ROOT / 'bench/python_en_traad.py'}:/bench.py:ro",
]
SERVERS = {
    "rust": ("Rust", "rust", [], []),
    "python": ("Python", "python", [], []),
    "python-1-traad": ("Python, 1 tråd", "python", SINGLE_THREAD, ["/bench.py"]),
}
# Belastningerne: (navn, sekunder, oha-argumenter)
LOADS = [
    # Fast, lavt tempo: svartid uden kø. --latency-correction tæller ventetid med.
    ("fast-20rps", 20, ["-q", "20", "-c", "4", "--latency-correction"]),
    # Så mange kald som muligt fra 1 og 16 samtidige klienter.
    ("max-c1", 15, ["-c", "1"]),
    ("max-c16", 20, ["-c", "16"]),
]


def docker(*args: str) -> str:
    result = subprocess.run(["docker", *args], check=True, capture_output=True, text=True)
    return result.stdout.strip()


def remove_server() -> None:
    subprocess.run(["docker", "rm", "-f", NAME], capture_output=True)


def fill_volume(data_dir: Path) -> None:
    """Kopier data til et Docker-volume.

    En mappe delt direkte fra macOS går gennem virtiofs, hvor fx `stat` er meget dyrere end på
    en rigtig disk. Begge servere kalder `stat` ved hvert kald.
    """
    subprocess.run(["docker", "volume", "rm", "-f", VOLUME], capture_output=True)
    docker(
        "run", "--rm", "--user", "0", "-v", f"{VOLUME}:/data", "-v", f"{data_dir}:/source:ro",
        "--entrypoint", "cp", IMAGES["python"][0], "-r", "/source/.", "/data/",
    )  # fmt: skip


def http_get(port: int, path: str) -> tuple[int, bytes]:
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("GET", path)
        response = connection.getresponse()
        return response.status, response.read()
    finally:
        connection.close()


def start_server(name: str, args: argparse.Namespace) -> tuple[int, float]:
    """Returnerer porten og sekunder fra `docker run` til første 200 på /predict."""
    _, image_key, before, after = SERVERS[name]
    image = IMAGES[image_key][0]
    remove_server()
    start = time.perf_counter()
    docker(
        "run", "-d", "--name", NAME, "--network", NETWORK, "--network-alias", "server",
        "--cpus", args.cpus, "--memory", args.memory, "--memory-swap", args.memory,
        "--read-only", "--tmpfs", "/tmp", "-v", f"{VOLUME}:/data:ro",
        "-p", "127.0.0.1::8000", *before, image, *after,
    )  # fmt: skip
    port = None
    while time.perf_counter() - start < 60:
        try:
            port = port or int(docker("port", NAME, "8000/tcp").splitlines()[0].rsplit(":", 1)[1])
            if http_get(port, args.path)[0] == 200:
                return port, time.perf_counter() - start
        except (OSError, http.client.HTTPException, subprocess.CalledProcessError, IndexError):
            pass
        time.sleep(0.005)
    raise RuntimeError(f"{image} svarede ikke:\n{docker('logs', NAME)}")


def oha(args: argparse.Namespace, seconds: int, extra: list[str]) -> dict:
    output = docker(
        "run", "--rm", "--network", NETWORK, "--cpus", "4", OHA,
        "--no-tui", "--output-format", "json", "-z", f"{seconds}s", *extra,
        f"http://server:8000{args.path}",
    )  # fmt: skip
    result = json.loads(output)
    statuses = result["statusCodeDistribution"]
    if set(statuses) != {"200"}:
        raise RuntimeError(f"uventede svar: {statuses} {result['errorDistribution']}")
    return result


def memory_mib() -> float:
    """Containerens hukommelse, som `docker stats` opgør den (cgroup uden inaktiv filcache)."""
    text = docker("stats", "--no-stream", "--format", "{{.MemUsage}}", NAME).split("/")[0]
    for unit, factor in (("GiB", 1024), ("MiB", 1), ("KiB", 1 / 1024)):
        if text.strip().endswith(unit):
            return float(text.strip().removesuffix(unit)) * factor
    raise RuntimeError(f"kan ikke læse hukommelsen: {text}")


def process_metric(port: int, name: str) -> float:
    for line in http_get(port, "/metrics")[1].decode().splitlines():
        if line.startswith(f"{name} "):
            return float(line.split()[1])
    raise RuntimeError(f"{name} mangler i /metrics")


def measure(name: str, round_number: int, args: argparse.Namespace, out: Path) -> dict:
    port, _ = start_server(name, args)
    oha(args, 3, ["-c", "4"])  # opvarmning, tæller ikke med
    time.sleep(2)
    row = {"image": name, "round": round_number, "load_average": os.getloadavg()[0]}
    row["memory_idle_mib"] = memory_mib()

    for load, seconds, extra in LOADS:
        samples: list[float] = []
        stop = threading.Event()

        def sample_memory(samples=samples, stop=stop) -> None:
            while not stop.is_set():
                samples.append(memory_mib())

        sampler = threading.Thread(target=sample_memory)
        # `docker stats` koster lidt CPU i VM'en, så kun under max-belastningen.
        if load == "max-c16":
            sampler.start()
        cpu_before = process_metric(port, "process_cpu_seconds_total")
        try:
            result = oha(args, seconds, extra)
        finally:
            stop.set()
            if sampler.is_alive():
                sampler.join()
        cpu = process_metric(port, "process_cpu_seconds_total") - cpu_before
        (out / "raw" / f"{name}-{round_number}-{load}.json").write_text(json.dumps(result))

        requests = result["statusCodeDistribution"]["200"]
        row[f"{load}.rps"] = result["summary"]["requestsPerSec"]
        row[f"{load}.p50_ms"] = result["latencyPercentiles"]["p50"] * 1000
        row[f"{load}.p99_ms"] = result["latencyPercentiles"]["p99"] * 1000
        # Kun under max-belastningen: Rust-målingen tæller i hele CPU-sekunder.
        if load == "max-c16":
            row[f"{load}.cpu_ms_per_request"] = cpu / requests * 1000
        if samples:
            row["memory_peak_mib"] = max(samples)

    row["rss_after_load_mib"] = process_metric(port, "process_resident_memory_bytes") / 2**20
    remove_server()
    return row


def image_sizes(image: str) -> dict:
    layers = docker("history", "--human=false", "--format", "{{.Size}}", image).split()
    # `docker save` indeholder de komprimerede lag, altså det, der skal hentes.
    saved = subprocess.run(["docker", "save", image], check=True, capture_output=True)
    compressed = len(saved.stdout)
    return {"unpacked_mb": sum(map(int, layers)) / 1e6, "compressed_mb": compressed / 1e6}


def environment(args: argparse.Namespace) -> dict:
    model = args.data_dir / "models"
    version = json.loads((model / "current.json").read_text())["version"]
    return {
        "time": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": f"{platform.system()} {platform.release()} {platform.machine()}",
        "host_cpus": os.cpu_count(),
        "docker": docker("info", "--format", "{{.ServerVersion}} {{.NCPU}} CPU {{.MemTotal}} B"),
        "other_containers": docker("ps", "--format", "{{.Names}}").splitlines(),
        "limits": {"cpus": args.cpus, "memory": args.memory},
        "path": args.path,
        "model_version": version,
        "model_json_bytes": (model / version / "model.json").stat().st_size,
        "response_bytes": None,
    }


# (overskrift, nøgle, antal decimaler)
TABLE = [
    ("Svartid p50 ved 20 kald/s (ms)", "fast-20rps.p50_ms", 2),
    ("Svartid p99 ved 20 kald/s (ms)", "fast-20rps.p99_ms", 2),
    ("Kald/s, 1 klient", "max-c1.rps", 0),
    ("Svartid p50, 1 klient (ms)", "max-c1.p50_ms", 2),
    ("Svartid p99, 1 klient (ms)", "max-c1.p99_ms", 2),
    ("Kald/s, 16 klienter", "max-c16.rps", 0),
    ("Svartid p50, 16 klienter (ms)", "max-c16.p50_ms", 2),
    ("Svartid p99, 16 klienter (ms)", "max-c16.p99_ms", 2),
    ("CPU-tid pr. kald, 16 klienter (ms)", "max-c16.cpu_ms_per_request", 2),
    ("Hukommelse i hvile (MiB)", "memory_idle_mib", 1),
    ("Hukommelse, højeste under 16 klienter (MiB)", "memory_peak_mib", 1),
    ("Cold start (s)", "cold_start_s", 3),
]


def table(rows: list[dict], sizes: dict) -> str:
    def cell(name: str, key: str, decimals: int) -> str:
        values = [row[key] for row in rows if row["image"] == name and key in row]
        if not values:
            return "-"
        middle, low, high = (
            f"{v:.{decimals}f}" for v in (statistics.median(values), min(values), max(values))
        )
        return f"{middle} ({low}-{high})"

    headers = " | ".join(title for title, *_ in SERVERS.values())
    lines = [f"| Måling: median (min-max) | {headers} |", "|---" + "|--:" * len(SERVERS) + "|"]
    for title, key, decimals in TABLE:
        cells = " | ".join(cell(name, key, decimals) for name in SERVERS)
        lines.append(f"| {title} | {cells} |")
    for title, key in (("Image, udpakket (MB)", "unpacked_mb"),
                       ("Image, komprimeret (MB)", "compressed_mb")):  # fmt: skip
        cells = " | ".join(f"{sizes[image][key]:.1f}" for _, image, *_ in SERVERS.values())
        lines.append(f"| {title} | {cells} |")
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--cold-starts", type=int, default=10)
    parser.add_argument("--cpus", default="1")
    parser.add_argument("--memory", default="512m")
    parser.add_argument("--date", default="2026-06-15", help="datoen, der forudsiges")
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()
    args.data_dir = Path(os.environ.get("DATA_DIR", "data")).resolve()
    args.path = f"/predict?date={args.date}"

    if not args.no_build:
        for image, dockerfile in IMAGES.values():
            docker("build", "-q", "-f", str(ROOT / dockerfile), "-t", image, str(ROOT))
    subprocess.run(["docker", "network", "create", NETWORK], capture_output=True)
    fill_volume(args.data_dir)

    out = ROOT / "bench" / "resultater" / datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    (out / "raw").mkdir(parents=True)
    info = environment(args)
    rows = []
    try:
        for name in SERVERS:  # alle skal svare ens, før det giver mening at måle
            port, _ = start_server(name, args)
            status, body = http_get(port, args.path)
            info["response_bytes"] = info["response_bytes"] or {}
            info["response_bytes"][name] = len(body)
            print(name, status, len(body), "bytes")

        # Rækkefølgen skiftes hver runde, så støj over tid rammer alle lige meget.
        for i in range(args.cold_starts):
            for name in list(IMAGES)[:: 1 if i % 2 else -1]:  # ét mål pr. image
                _, seconds = start_server(name, args)
                rows.append({"image": name, "cold_start_s": seconds})
                print(f"cold start {i + 1} {name}: {seconds:.3f} s", flush=True)
        for i in range(args.rounds):
            for name in list(SERVERS)[:: 1 if i % 2 else -1]:
                row = measure(name, i + 1, args, out)
                rows.append(row)
                print(json.dumps(row), flush=True)
    finally:
        remove_server()
        subprocess.run(["docker", "network", "rm", NETWORK], capture_output=True)
        subprocess.run(["docker", "volume", "rm", VOLUME], capture_output=True)

    sizes = {name: image_sizes(image) for name, (image, _) in IMAGES.items()}
    result = {"environment": info, "images": sizes, "measurements": rows}
    (out / "resultat.json").write_text(json.dumps(result, indent=2) + "\n")
    (out / "tabel.md").write_text(table(rows, sizes))
    print(table(rows, sizes))
    print(f"gemt i {out}")


if __name__ == "__main__":
    main()
