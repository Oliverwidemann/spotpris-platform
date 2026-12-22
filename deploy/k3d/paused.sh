#!/bin/sh
# Kør en kommando, mens CronJobs er sat på pause, og intet andet job kører.
# Brug: paused.sh <context> <namespace> <kommando> [argumenter]
set -eu
context=$1
namespace=$2
shift 2
k() { kubectl --context "$context" -n "$namespace" "$@"; }

suspend() {
  for name in $(k get cronjobs -o name); do
    k patch "$name" -p "{\"spec\":{\"suspend\":$1}}" >/dev/null
  done
}

# Genoptages også, hvis kommandoen fejler eller afbrydes.
trap 'suspend false' EXIT
trap 'exit 130' INT TERM
suspend true

waited=0
while [ -n "$(k get jobs -o 'jsonpath={.items[?(@.status.active)].metadata.name}')" ]; do
  [ "$waited" -lt 1800 ] || { echo "et job kører stadig efter 30 minutter" >&2; exit 1; }
  [ "$waited" -gt 0 ] || echo "venter på et job, der allerede kører"
  sleep 5
  waited=$((waited + 5))
done

"$@"
