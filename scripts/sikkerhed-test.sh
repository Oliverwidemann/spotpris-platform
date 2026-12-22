#!/bin/sh
# Viser, at tilladt trafik virker, og at forbudt trafik blokeres. Ændrer intet ud over
# kortlivede prøve-pods. Brug: scripts/sikkerhed-test.sh [kubectl-context]
set -eu
context=${1:-k3d-spotpris}
k() { kubectl --context "$context" -n spotpris "$@"; }

image=$(k get deploy spotpris -o 'jsonpath={.spec.template.spec.containers[0].image}')
ip_of() { k get pods -l "app=$1" --field-selector=status.phase=Running -o 'jsonpath={.items[0].status.podIP}'; }
serving=$(ip_of spotpris)
prometheus=$(ip_of prometheus)
ksm=$(ip_of kube-state-metrics)
grafana=$(ip_of grafana)
failed=0

report() { # <forventet ja|nej> <faktisk ja|nej> <tekst>
  if [ "$1" = "$2" ]; then mark=OK; else mark=FEJL; failed=1; fi
  if [ "$1" = ja ]; then want="tilladt "; else want="spaerret"; fi
  echo "$mark  $want  $3"
}

# Prøver en TCP-forbindelse fra en kørende pod (busybox nc).
from() { # <forventet> <deployment> <vært> <port>
  if k exec "deploy/$2" -- sh -c "nc -w 3 $3 $4 </dev/null >/dev/null 2>&1" 2>/dev/null; then got=ja; else got=nej; fi
  report "$1" "$got" "$2 -> $3:$4"
}

PY='import socket,sys,time
time.sleep(5)  # reglerne for en ny pod er et øjeblik om at komme på plads
for target in sys.argv[1:]:
    host, port = target.rsplit(":", 1)
    try:
        socket.create_connection((host, int(port)), 4).close()
        print(target, "ja")
    except OSError:
        print(target, "nej")'

# Starter en pod med de givne labels og prøver alle mål derfra.
probe() { # <navn> <labels> <forventet=vært:port>...
  name="proeve-$1"
  labels=$2
  shift 2
  targets=""
  for item in "$@"; do targets="$targets ${item#*=}"; done
  k delete pod "$name" --ignore-not-found --wait=true >/dev/null
  overrides=$(python3 -I -c '
import json, sys
name, image, code, targets = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4].split()
print(json.dumps({"apiVersion": "v1", "spec": {
    "serviceAccountName": "spotpris-job",
    "securityContext": {"runAsNonRoot": True, "runAsUser": 10001,
                        "seccompProfile": {"type": "RuntimeDefault"}},
    "containers": [{"name": name, "image": image, "command": ["python", "-c", code, *targets],
                    "resources": {"limits": {"cpu": "200m", "memory": "64Mi"}},
                    "securityContext": {"allowPrivilegeEscalation": False,
                                        "capabilities": {"drop": ["ALL"]}}}]}}))' \
    "$name" "$image" "$PY" "$targets")
  k run "$name" --image="$image" --restart=Never --labels="$labels" --overrides="$overrides" >/dev/null
  k wait --for=jsonpath='{.status.phase}'=Succeeded "pod/$name" --timeout=180s >/dev/null
  result=$(k logs "$name")
  for item in "$@"; do
    want=${item%%=*}
    target=${item#*=}
    got=$(printf '%s\n' "$result" | awk -v t="$target" '$1 == t {print $2}')
    report "$want" "$got" "$name ($labels) -> $target"
  done
  k delete pod "$name" --wait=false >/dev/null
}

echo "== NetworkPolicies ($context)"
probe ingest app=spotpris-job,spotpris/internet=https \
  ja=api.energidataservice.dk:443 nej=1.1.1.1:80 nej=169.254.169.254:80 \
  "nej=$prometheus:9090" "nej=$serving:8000" nej=kubernetes.default.svc:443
probe job app=spotpris-job \
  nej=1.1.1.1:443 nej=api.energidataservice.dk:443 "nej=$serving:8000" "nej=$prometheus:9090"
probe ukendt app=ukendt \
  "nej=$serving:8000" "nej=$prometheus:9090" "nej=$grafana:3000" "nej=$ksm:8080" nej=1.1.1.1:443

from ja prometheus "$serving" 8000
from ja prometheus "$ksm" 8080
from nej prometheus "$grafana" 3000
from nej prometheus 1.1.1.1 443
from ja grafana "$prometheus" 9090
from nej grafana "$serving" 8000
from nej grafana 1.1.1.1 443

for target in "1.1.1.1:443" "$prometheus:9090"; do
  if k exec deploy/spotpris -- python -c "import socket; socket.create_connection(('${target%:*}', ${target#*:}), 4)" >/dev/null 2>&1; then got=ja; else got=nej; fi
  report nej "$got" "serving -> $target"
done

echo "== ServiceAccount-tokens"
for d in spotpris grafana; do
  if k exec "deploy/$d" -- ls /var/run/secrets/kubernetes.io/serviceaccount/token >/dev/null 2>&1; then got=ja; else got=nej; fi
  report nej "$got" "token i $d"
done

echo "== RBAC"
can() { # <forventet> <serviceaccount> <verbum> <ressource>
  if k auth can-i "$3" "$4" --as="system:serviceaccount:spotpris:$2" >/dev/null 2>&1; then got=ja; else got=nej; fi
  report "$1" "$got" "$2 maa $3 $4"
}
can ja prometheus list pods
can nej prometheus get secrets
can nej prometheus delete pods
can ja kube-state-metrics list jobs.batch
can nej kube-state-metrics get secrets
can nej spotpris-serving list pods
can nej spotpris-job get secrets

echo "== Pod Security (restricted)"
if out=$(k run proeve-root --image="$image" --restart=Never --dry-run=server 2>&1); then got=ja; else got=nej; fi
report nej "$got" "pod uden securityContext: $(echo "$out" | head -c 90)"

[ "$failed" = 0 ] && echo "alt som forventet" || { echo "noget var ikke som forventet" >&2; exit 1; }
