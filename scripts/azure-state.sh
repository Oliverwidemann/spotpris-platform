# Fælles for azure-up.sh og azure-down.sh (hentes med `.`): hvor Terraform-state ligger.
# Forventer $root og funktionen die.
#
# State ligger i repoets fælles git-mappe (.git/spotpris-terraform/). Den er den samme fra alle
# worktrees, overlever at et worktree slettes, og kan ikke committes.

common_dir=$(git -C "$root" rev-parse --path-format=absolute --git-common-dir) ||
  die "kan ikke finde git-mappen; Terraform-state ligger i den"
state_dir="$common_dir/spotpris-terraform"
state_file="$state_dir/terraform.tfstate"
subscription_file="$state_dir/subscription-id"

# Sandt, hvis filen beskriver ressourcer. En ulæselig fil tæller med, så den ikke overses.
has_resources() {
  [ -s "$1" ] || return 1
  python3 -I -c '
import json, sys
try:
    empty = not json.load(open(sys.argv[1]))["resources"]
except Exception:
    empty = False
sys.exit(1 if empty else 0)' "$1"
}

# Før lå state i infra/azure/ i det worktree, scriptet blev kørt fra. Den flyttes hertil.
adopt_old_state() {
  local dir old found="" count=0
  while IFS= read -r dir; do
    old="$dir/infra/azure/terraform.tfstate"
    if has_resources "$old"; then
      found=$old
      count=$((count + 1))
      echo "gammel Terraform-state: $old" >&2
    fi
  done < <(git -C "$root" worktree list --porcelain | sed -n 's/^worktree //p')

  [ "$count" -gt 0 ] || return 0
  [ "$count" -eq 1 ] || die "der er flere gamle state-filer med ressourcer (se ovenfor); behold den rigtige og omdøb de andre"
  has_resources "$state_file" && die "der er state både i $state_file og i $found; omdøb den forkerte"
  [ ! -e "$(dirname "$found")/.terraform.tfstate.lock.info" ] ||
    die "terraform kører ser det ud til stadig på $found; vent, til den er færdig"

  mkdir -p "$state_dir"
  chmod 700 "$state_dir"
  cp -p "$found" "$state_file.tmp"
  mv "$state_file.tmp" "$state_file"
  mv "$found" "$found.flyttet"
  echo "state flyttet til $state_file (den gamle hedder nu $found.flyttet)" >&2
}

# Abonnementet, ressourcerne blev oprettet i. State fra før filen fandtes har det i sine id'er.
recorded_subscription() {
  if [ -s "$subscription_file" ]; then
    cat "$subscription_file"
  elif has_resources "$state_file"; then
    grep -o '/subscriptions/[^/"]*' "$state_file" | head -n 1 | cut -d/ -f3 || true
  fi
}

tf_init() {
  mkdir -p "$state_dir"
  chmod 700 "$state_dir"
  tf init -input=false -reconfigure -backend-config="path=$state_file" >/dev/null
}
