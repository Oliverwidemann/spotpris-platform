#!/bin/sh
# Kør en kommando, mens CronJobs er sat på pause, og intet andet job kører.
# Brug: paused.sh <context> <namespace> <kommando> [argumenter]
# Fejler lukket: kan kubectl ikke svare, køres kommandoen ikke.
set -eu
context=$1
namespace=$2
shift 2
k() { kubectl --context "$context" -n "$namespace" "$@"; }

# mkdir er atomisk, så kun én kørsel ad gangen på denne maskine.
lock="${TMPDIR:-/tmp}/spotpris-paused-$context-$namespace.lock"
if ! mkdir "$lock" 2>/dev/null; then
  echo "en anden kørsel er i gang (eller blev slået hårdt ihjel). Er der ingen: rmdir $lock" >&2
  exit 1
fi
suspended=
cronjobs=

suspend() {
  for name in $cronjobs; do
    k patch "$name" -p "{\"spec\":{\"suspend\":$1}}" >/dev/null || return 1
  done
}

# Genoptages også, hvis kommandoen fejler eller afbrydes.
cleanup() {
  status=$?
  if [ -n "$suspended" ] && ! suspend false; then
    echo "ADVARSEL: CronJobs i $namespace kan stadig være på pause; se kubectl get cronjobs" >&2
    [ "$status" -ne 0 ] || status=1
  fi
  rmdir "$lock"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

# Tildelinger, så set -e stopper ved fejl; i `for` og `[ ]` ville fejlen blive overset.
cronjobs=$(k get cronjobs -o name)
suspended=1
suspend true

waited=0
while :; do
  active=$(k get jobs -o 'jsonpath={.items[?(@.status.active)].metadata.name}')
  [ -n "$active" ] || break
  [ "$waited" -lt 1800 ] || { echo "et job kører stadig efter 30 minutter" >&2; exit 1; }
  [ "$waited" -gt 0 ] || echo "venter på et job, der allerede kører"
  sleep 5
  waited=$((waited + 5))
done

"$@"
