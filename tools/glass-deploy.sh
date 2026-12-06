#!/bin/sh
# Put main on the mirror from a clean clone: only what changed since
# the last deploy, never a mirror of the whole tree (the Pi keeps its own tokens, notes, widget
# preferences and wake clips beside the repo's files, and a --delete would take them).
#
#   tools/glass-deploy.sh               pull main, deploy it
#   tools/glass-deploy.sh --dry-run     say what it would do
#   tools/glass-deploy.sh --no-restart  copy and build, but leave glassd running as it is
#   tools/glass-deploy.sh --anytime     restart even in the night (someone may sleep beside it)
#
# Files come from the commit (git archive), not the working tree. glassd is rebuilt off the Pi with
# tools/pi-build.sh only when its Rust changed, restarted when its config changed; the page reloads
# itself. The deployed commit is kept on the Pi in ~/glass/.deployed.
#
# A household checkout at household/ (household.md) is pulled too and goes over whole, as
# ~/glass/household, its commit kept in ~/glass/.deployed-household.
set -eu
cd "$(dirname "$0")/.."
host=${GLASS_HOST:-fj@glass-pi.local}
dry=; norestart=; anytime=
for a in "$@"; do
  case $a in
    --dry-run) dry=1 ;; --no-restart) norestart=1 ;; --anytime) anytime=1 ;;
    *) echo "unknown option: $a"; exit 2 ;;
  esac
done

[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || { echo "this clone isn't on main"; exit 1; }
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "this clone has uncommitted changes; deploy from a clean one"; exit 1; }
git fetch -q origin main
git merge -q --ff-only origin/main
head=$(git rev-parse HEAD)

prev=$(ssh "$host" 'cat ~/glass/.deployed 2>/dev/null' || true)
if [ -z "$prev" ] || ! git cat-file -e "$prev^{commit}" 2>/dev/null; then
  echo "the mirror has no known deployed commit; set it once: ssh $host 'echo <commit> > ~/glass/.deployed'"
  exit 1
fi

hhead=; hprev=; hall=; hgone=
if [ -e household/.git ]; then
  [ -z "$(git -C household status --porcelain --untracked-files=no)" ] || { echo "household/ has uncommitted changes"; exit 1; }
  if git -C household rev-parse -q --verify '@{u}' >/dev/null; then
    git -C household pull -q --ff-only
  fi
  hhead=$(git -C household rev-parse HEAD)
  hprev=$(ssh "$host" 'cat ~/glass/.deployed-household 2>/dev/null' || true)
  if [ -n "$hprev" ] && git -C household cat-file -e "$hprev^{commit}" 2>/dev/null; then
    hall=$(git -C household diff --name-only --no-renames "$hprev" "$hhead")
    hgone=$(git -C household diff --name-only --no-renames --diff-filter=D "$hprev" "$hhead")
  else
    hprev=; hall=$(git -C household ls-files)   # first time: all of it counts as changed
  fi
fi
if [ "$prev" = "$head" ] && [ "$hprev" = "$hhead" ] && [ -z "$hall" ]; then
  echo "the mirror already runs $(git log --oneline -1 "$head")"; exit 0
fi

copy=$(git diff --name-only --no-renames --diff-filter=d "$prev" "$head")
gone=$(git diff --name-only --no-renames --diff-filter=D "$prev" "$head")
all=$(printf '%s\n%s\n' "$copy" "$gone")
rust=$(echo "$all" | grep -E '^(glassd/(src/|Cargo\.|build\.rs)|vendor/)' || true)
config=$(echo "$all" | grep -E '^glassd/' | grep -vE '^glassd/(src/|Cargo\.|build\.rs|evals/|tests/|README)' || true)
# the household's plugins are glassd's Rust; its settings files are glassd's config
rust="$rust$(echo "$hall" | grep -E '^glassd/' | sed 's|^|household/|' || true)"
config="$config$(echo "$hall" | grep -E '\.toml$' | grep -v '^evals' | sed 's|^|household/|' || true)"

hour=$(ssh "$host" 'date +%H')
night=; { [ "$hour" -ge 22 ] || [ "$hour" -lt 7 ]; } && [ -z "$anytime" ] && night=1
restart=; { [ -n "$rust" ] || [ -n "$config" ]; } && [ -z "$norestart" ] && [ -z "$night" ] && restart=1

echo "deploying $(git rev-list --count "$prev..$head") commit(s) to the mirror:"
git log --oneline "$prev..$head" | sed 's/^/  /'
echo "files: $(echo "$copy" | grep -c . || true) to copy, $(echo "$gone" | grep -c . || true) to remove"
[ -n "$hhead" ] && [ "$hprev" != "$hhead" ] && echo "household: ${hprev:-(first deploy)} -> $(git -C household log --oneline -1 "$hhead")"
[ -n "$rust" ] && echo "glassd: rebuild (Rust changed)"
[ -z "$rust" ] && [ -n "$config" ] && echo "glassd: restart (config changed)"
[ -n "$night" ] && { [ -n "$rust" ] || [ -n "$config" ]; } && echo "glassd: no restart, it's quiet hours on the mirror (--anytime to override)"
[ -n "$dry" ] && exit 0

[ -n "$copy" ] && git archive "$head" -- $copy | ssh "$host" 'tar -x -C ~/glass'
[ -n "$gone" ] && ssh "$host" "cd ~/glass && rm -f -- $(echo $gone)"
if [ -n "$hhead" ]; then
  git -C household archive "$hhead" | ssh "$host" 'mkdir -p ~/glass/household && tar -x -C ~/glass/household'
  [ -n "$hgone" ] && ssh "$host" "cd ~/glass/household && rm -f -- $(echo $hgone)"
fi
if [ -n "$rust" ]; then
  if [ -n "$restart" ]; then tools/pi-build.sh; else tools/pi-build.sh --no-restart; fi
elif [ -n "$restart" ]; then
  ssh "$host" 'systemctl --user restart glassd && timeout 60 sh -c "until curl -sf localhost:8000/health >/dev/null; do sleep 1; done" && echo "glassd restarted"'
fi
ssh "$host" "echo $head > ~/glass/.deployed"
[ -n "$hhead" ] && ssh "$host" "echo $hhead > ~/glass/.deployed-household"
echo "the mirror now has $(git log --oneline -1 "$head")"
