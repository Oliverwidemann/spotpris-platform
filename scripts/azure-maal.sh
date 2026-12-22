#!/usr/bin/env bash
# Måler det samme i k3d og i Azure: cold start, pod-genstart, latency og image pull.
# Brug: scripts/azure-maal.sh k3d|azure
# Serveren skaleres ned og pods slettes undervejs.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
case ${1:-} in
  k3d) context=k3d-spotpris ;;
  azure) context=spotpris; export KUBECONFIG="$root/infra/azure/kubeconfig" ;;
  *) echo "brug: $0 k3d|azure" >&2; exit 2 ;;
esac

exec python3 -I - "$context" "$1" <<'PY'
import json, re, statistics, subprocess, sys, time, urllib.request

context, env = sys.argv[1], sys.argv[2]


def k(*args):
    cmd = ["kubectl", "--context", context, "-n", "spotpris", *args]
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def serving_pods():
    return json.loads(k("get", "pods", "-l", "app=spotpris", "-o", "json"))["items"]


def ready(pod):
    return "deletionTimestamp" not in pod["metadata"] and any(
        c["type"] == "Ready" and c["status"] == "True" for c in pod["status"].get("conditions", [])
    )


def wait_for(condition, timeout=600):
    start = time.monotonic()
    while not condition(serving_pods()):
        if time.monotonic() - start > timeout:
            raise SystemExit("tidsfristen udløb")
        time.sleep(0.2)
    return time.monotonic() - start


def percentiles(values):
    cuts = statistics.quantiles(values, n=100, method="inclusive")
    return cuts[49], cuts[94], cuts[98]


rows = []

# Image pull: kubelet'ens egne hændelser. Findes kun cirka en time efter hentningen.
events = json.loads(k("get", "events", "-o", "json"))["items"]
pulls = {}
for event in events:
    found = re.search(
        r'Successfully pulled image "([^"]+)" in ([0-9.ms]+).*?(?:Image size: (\d+) bytes|$)',
        event.get("message", ""),
    )
    if found and "spotpris-" in found[1]:
        name = found[1].split("/")[-1].split(":")[0]
        size = f", {int(found[3]) / 1e6:.0f} MB" if found[3] else ""
        pulls[name] = f"{found[2]}{size}"
for name in ("spotpris-serving", "spotpris-ingest"):
    note = "ingen hændelse (lokalt importeret eller ældre end en time)"
    rows.append((f"Image pull {name}", pulls.get(name, note)))

# Cold start: ingen pods til to klar (image ligger allerede på noden).
cold = []
for _ in range(3):
    k("scale", "deployment/spotpris", "--replicas=0")
    wait_for(lambda pods: not pods)
    k("scale", "deployment/spotpris", "--replicas=2")
    cold.append(wait_for(lambda pods: sum(map(ready, pods)) == 2))
rows.append(("Cold start, 0 til 2 klar (median af 3)", f"{statistics.median(cold):.1f} s"))

# Pod-genstart: slet en pod og vent på, at der igen er to klar.
restarts = []
for _ in range(5):
    victim = serving_pods()[0]["metadata"]["name"]
    start = time.monotonic()
    k("delete", "pod", victim, "--wait=false")
    wait_for(
        lambda pods: sum(ready(p) for p in pods if p["metadata"]["name"] != victim) == 2
    )
    restarts.append(time.monotonic() - start)
    wait_for(lambda pods: len(pods) == 2)
rows.append(
    ("Ny pod klar efter sletning (median, maks af 5)",
     f"{statistics.median(restarts):.1f} s, {max(restarts):.1f} s")
)

# Latency inde i pod'en: serveren og dens lager, uden netværk udefra.
inside = k(
    "exec", "deploy/spotpris", "--", "python", "-c",
    "import time, urllib.request as u\n"
    "for i in range(220):\n"
    "    t = time.perf_counter()\n"
    "    u.urlopen('http://127.0.0.1:8000/predict', timeout=30).read()\n"
    "    if i >= 20: print((time.perf_counter() - t) * 1000)\n",
)
p50, p95, p99 = percentiles([float(line) for line in inside.split()])
rows.append(("/predict i pod'en, p50 / p95 / p99 (200 kald)", f"{p50:.1f} / {p95:.1f} / {p99:.1f} ms"))

# Latency set fra Mac'en gennem port-forward (samme vej i begge miljøer).
forward = subprocess.Popen(
    ["kubectl", "--context", context, "-n", "spotpris", "port-forward", "svc/spotpris", "18765:80"],
    stdout=subprocess.DEVNULL,
)
try:
    for _ in range(100):
        try:
            urllib.request.urlopen("http://127.0.0.1:18765/health", timeout=5).read()
            break
        except OSError:
            time.sleep(0.2)
    outside = []
    for i in range(220):
        start = time.perf_counter()
        urllib.request.urlopen("http://127.0.0.1:18765/predict", timeout=30).read()
        if i >= 20:
            outside.append((time.perf_counter() - start) * 1000)
finally:
    forward.terminate()
    forward.wait()
p50, p95, p99 = percentiles(outside)
rows.append(("/predict fra Mac'en, p50 / p95 / p99 (200 kald)", f"{p50:.1f} / {p95:.1f} / {p99:.1f} ms"))

node = json.loads(k("get", "nodes", "-o", "json"))["items"]
info = node[0]["status"]["nodeInfo"]
print(f"\n| Måling | {env} |\n|---|--:|")
print(f"| Noder, arkitektur, Kubernetes | {len(node)}, {info['architecture']}, {info['kubeletVersion']} |")
for name, value in rows:
    print(f"| {name} | {value} |")
PY
