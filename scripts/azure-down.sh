#!/usr/bin/env bash
# River alt ned i Azure og kontrollerer, at intet er tilbage. Kan køres igen.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
tf() { terraform -chdir="$root/infra/azure" "$@"; }

subscription=$(az account show --query id -o tsv)
export ARM_SUBSCRIPTION_ID=$subscription
# Terraform kræver en værdi, også når der kun slettes. terraform.tfvars vinder over denne.
export TF_VAR_budget_email=${TF_VAR_budget_email:-ingen@example.invalid}

tf init -input=false >/dev/null
status=0
tf destroy -input=false -auto-approve || status=$?
rm -f "$root/infra/azure/kubeconfig" "$root/infra/azure/spotpris.tfplan" "$root/infra/azure/bootstrap.tmp.yaml"

echo
echo "== Kontrollerer, at ingen resource groups er tilbage"
left() {
  az group list --subscription "$subscription" \
    --query "[?contains(to_string(name), 'spotpris') || contains(to_string(name), 'SPOTPRIS')].name" -o tsv
}
# MC_-gruppen slettes af AKS og kan være et øjeblik om det.
for _ in $(seq 1 30); do
  remaining=$(left)
  [ -z "$remaining" ] && break
  sleep 20
done

if [ -n "$remaining" ]; then
  echo "FEJL: disse grupper findes stadig og kan koste penge:" >&2
  echo "$remaining" >&2
  echo "Prøv igen. Er Terraform-state gået tabt, så slet dem i portalen eller med" >&2
  echo "  az group delete --name <navn>" >&2
  echo "og slet budgettet 'spotpris-budget' under Cost Management." >&2
  exit 1
fi
if [ "$status" -ne 0 ]; then
  echo "FEJL: grupperne er væk, men terraform destroy fejlede (fx budgettet). Kør igen." >&2
  exit "$status"
fi
echo "Ingen spotpris-grupper tilbage."
