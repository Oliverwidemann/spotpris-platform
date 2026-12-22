#!/usr/bin/env bash
# River alt ned i Azure og kontrollerer, at intet er tilbage. Kan køres igen.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
tf() { terraform -chdir="$root/infra/azure" "$@"; }

die() { echo "STOP: $*" >&2; exit 1; }
. "$root/scripts/azure-state.sh"

subscription=$(az account show --query id -o tsv)
export ARM_SUBSCRIPTION_ID=$subscription

adopt_old_state
recorded=$(recorded_subscription)
if [ -n "$recorded" ] && [ "$recorded" != "$subscription" ]; then
  die "ressourcerne blev oprettet i abonnement $recorded, men det aktive er $subscription.
Skift med: az account set --subscription $recorded"
fi

# Fejler destroy, slettes grupperne stadig nedenfor. -var vinder over terraform.tfvars, og
# værdien bruges ikke, når der kun slettes.
status=0
{ tf_init && tf destroy -input=false -auto-approve -var budget_email=ingen@example.invalid; } ||
  status=$?
rm -f "$root/infra/azure/kubeconfig" "$root/infra/azure/spotpris.tfplan" "$root/infra/azure/bootstrap.tmp.yaml"

# Sikkerhedsnet: ting, Terraform ikke kender (tabt state, halv apply), må ikke blive og koste.
for group in spotpris MC_spotpris; do
  if [ "$(az group exists --subscription "$subscription" --name "$group")" = true ]; then
    echo "gruppen $group findes stadig; sletter den"
    az group delete --subscription "$subscription" --name "$group" --yes ||
      echo "kunne ikke slette $group; kontrolleres nedenfor" >&2
  fi
done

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
  echo "Prøv igen, eller slet dem i portalen eller med" >&2
  echo "  az group delete --name <navn>" >&2
  echo "og slet budgettet 'spotpris-budget' under Cost Management." >&2
  exit 1
fi
if [ "$status" -ne 0 ]; then
  echo "FEJL: grupperne er væk, men terraform destroy fejlede (fx budgettet). Kør igen." >&2
  exit "$status"
fi
rm -f "$subscription_file"
echo "Ingen spotpris-grupper tilbage."
