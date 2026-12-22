#!/usr/bin/env bash
# Rejser hele stakken i Azure. Kan køres igen. Riv ned bagefter med scripts/azure-down.sh.
#
# Kræver az (logget ind), terraform, docker og kubectl, og en emailadresse til
# budgetalarmen i infra/azure/terraform.tfvars eller TF_VAR_budget_email.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
tf() { terraform -chdir="$root/infra/azure" "$@"; }
export KUBECONFIG="$root/infra/azure/kubeconfig"
k() { kubectl --context spotpris -n spotpris "$@"; }
step() { printf '\n== %s\n' "$*"; }
die() { echo "STOP: $*" >&2; exit 1; }

for tool in az terraform docker kubectl python3 openssl; do
  command -v "$tool" >/dev/null || die "$tool mangler"
done
# Images bygges efter terraform apply. Uden Docker ville klyngen stå og koste penge.
docker info >/dev/null 2>&1 || die "Docker svarer ikke; start Docker Desktop"
. "$root/scripts/azure-state.sh"

step "Kontrollerer abonnementet (før alt andet)"
subscription=$(az account show --query id -o tsv) || die "kør 'az login' først"
az rest --method get \
  --url "https://management.azure.com/subscriptions/$subscription?api-version=2022-12-01" -o json |
  python3 -I -c '
import json, sys
s = json.load(sys.stdin)
p = s["subscriptionPolicies"]
print("abonnement:", s["displayName"], "| status:", s["state"], "| kvote:", p["quotaId"], "| spending limit:", p["spendingLimit"])
ok = s["state"] == "Enabled" and p["quotaId"].startswith("AzureForStudents") and p["spendingLimit"] == "On"
sys.exit(0 if ok else 1)' ||
  die "abonnementet er ikke et aktivt Azure for Students med spending limit slået til"
export ARM_SUBSCRIPTION_ID=$subscription

adopt_old_state
recorded=$(recorded_subscription)
if has_resources "$state_file" && [ -n "$recorded" ] && [ "$recorded" != "$subscription" ]; then
  die "der findes ressourcer i et andet abonnement; skift med 'az account set' eller riv dem ned først"
fi

grep -qs '^[[:space:]]*budget_email' "$root/infra/azure/terraform.tfvars" || [ -n "${TF_VAR_budget_email:-}" ] ||
  die "sæt budget_email i infra/azure/terraform.tfvars (se terraform.tfvars.example) eller TF_VAR_budget_email"

step "Registrerer resource providers (gratis, sker kun første gang)"
for provider in Microsoft.ContainerService Microsoft.ContainerRegistry Microsoft.Storage \
  Microsoft.Compute Microsoft.Network Microsoft.ManagedIdentity Microsoft.Consumption; do
  echo "$provider"
  az provider register --subscription "$subscription" --namespace "$provider" --wait
done

tf_init
# Værdierne hentes fra Terraform, så terraform.tfvars også gælder her.
value() { echo "var.$1" | tf console | tr -d '"'; }
location=$(TF_VAR_budget_email=${TF_VAR_budget_email:-x@example.invalid} value location)
vm_size=$(TF_VAR_budget_email=${TF_VAR_budget_email:-x@example.invalid} value node_vm_size)

step "Kontrollerer $vm_size i $location"
arch=$(az vm list-skus --subscription "$subscription" -l "$location" --size "$vm_size" -o json |
  python3 -I -c '
import json, sys
name = sys.argv[1]
for sku in json.load(sys.stdin):
    if sku["name"] == name and not any(r["type"] == "Location" for r in sku["restrictions"]):
        caps = {c["name"]: c["value"] for c in sku["capabilities"]}
        print({"Arm64": "arm64", "x64": "amd64"}[caps["CpuArchitectureType"]])
        break' "$vm_size")
[ -n "$arch" ] || die "$vm_size kan ikke bruges i $location med dette abonnement"
echo "arkitektur: linux/$arch"
echo "vCPU-kvote i regionen:"
az vm list-usage --subscription "$subscription" -l "$location" -o table | grep -E 'Name|Total Regional|BPS|BAS|Bps|Bas' || true

step "Terraform apply"
plan="$root/infra/azure/spotpris.tfplan"
tf plan -input=false -out="$plan"
# Gemmes ved state (ikke i git), så azure-down.sh ikke river ned i det forkerte abonnement.
echo "$subscription" >"$subscription_file"
# Herfra kan der findes ressourcer, der koster. Enhver afbrydelse skal sige det højt.
finished=
warn_cost() {
  [ -z "$finished" ] || return 0
  printf '\n%s\n%s\n  %s\n' \
    "ADVARSEL: azure-up.sh stoppede efter, at terraform apply var gået i gang." \
    "Der kan findes ressourcer i Azure, som koster penge. Riv dem ned med:" \
    "  $root/scripts/azure-down.sh" >&2
}
trap warn_cost EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
tf apply -input=false "$plan"
rm -f "$plan"

out() { tf output -raw "$1"; }
acr=$(out acr_name)
registry=$(out acr_login_server)

step "Bygger linux/$arch-images og skubber dem til $registry"
az acr login --subscription "$subscription" --name "$acr"
image_ref() { # <navn> <dockerfile>
  # && hele vejen: set -e gælder ikke inde i $(...) på macOS' bash.
  local tag
  docker build --platform "linux/$arch" --provenance=false -f "$root/$2" -t "$1:azure" "$root" >&2 &&
    tag=$(docker image inspect "$1:azure" --format '{{.Id}}' | cut -d: -f2 | cut -c1-12) &&
    docker tag "$1:azure" "$registry/$1:$tag" &&
    docker push "$registry/$1:$tag" >&2 &&
    echo "$registry/$1:$tag"
}
ingest_image=$(image_ref spotpris-ingest rust/ingest/Dockerfile)
serving_image=$(image_ref spotpris-serving serving/python/Dockerfile)

step "Forbinder til klyngen (egen kubeconfig, din egen røres ikke)"
az aks get-credentials --subscription "$subscription" -g spotpris -n spotpris \
  --file "$KUBECONFIG" --context spotpris --overwrite-existing
chmod 600 "$KUBECONFIG"

step "Udruller"
render() {
  sed -e "s#image: spotpris-ingest:dev#image: $ingest_image#" \
    -e "s#image: spotpris-serving:dev#image: $serving_image#" \
    -e "s#__STORAGE_ACCOUNT__#$(out storage_account)#g" \
    -e "s#__READER_CLIENT_ID__#$(out reader_client_id)#g" \
    -e "s#__WRITER_CLIENT_ID__#$(out writer_client_id)#g"
}
kubectl --context spotpris apply -f "$root/deploy/base/namespace.yaml"
# Laves kun, hvis den mangler. Kodeordet går via stdin, ikke kommandolinjen.
k get secret grafana-admin >/dev/null 2>&1 ||
  printf 'admin-password=%s\n' "$(openssl rand -hex 16)" | k create secret generic grafana-admin --from-env-file=/dev/stdin
kubectl --context spotpris kustomize "$root/deploy/azure" | render | kubectl --context spotpris apply -f -
for d in prometheus kube-state-metrics grafana; do
  k rollout status "deployment/$d" --timeout=600s
done

step "Første opsætning: historik, træning og forudsigelse"
# Rolletildelinger kan være nogle minutter om at slå igennem; mount'et prøves igen så længe.
job="$root/infra/azure/bootstrap.tmp.yaml"
render <"$root/deploy/base/bootstrap-job.yaml" >"$job"
sh "$root/deploy/k3d/paused.sh" spotpris spotpris sh -c '
  set -e
  name=$(kubectl --context spotpris create -f "$1" -o name)
  echo "$name"
  kubectl --context spotpris -n spotpris wait --for=condition=Complete "$name" --timeout=3600s || {
    kubectl --context spotpris -n spotpris describe "$name"
    kubectl --context spotpris -n spotpris get events --sort-by=.lastTimestamp | tail -20
    kubectl --context spotpris -n spotpris logs "$name" --all-containers --tail=50
    exit 1
  }' sh "$job"
rm -f "$job"
k rollout status deployment/spotpris --timeout=600s

step "Kontrollerer NetworkPolicies og rettigheder"
"$root/scripts/sikkerhed-test.sh" spotpris ||
  echo "ADVARSEL: en sikkerhedskontrol var ikke som forventet (klyngen kører, se ovenfor)" >&2

step "Færdig"
cat <<TEXT
Klyngen koster penge, indtil den rives ned: scripts/azure-down.sh

export KUBECONFIG=$KUBECONFIG
kubectl --context spotpris -n spotpris port-forward svc/spotpris 18000:80      # API
kubectl --context spotpris -n spotpris port-forward svc/grafana 13000:3000     # Grafana, bruger admin
kubectl --context spotpris -n spotpris get secret grafana-admin -o jsonpath='{.data.admin-password}' | base64 -d
scripts/azure-maal.sh azure                                                    # målinger
TEXT
finished=1
