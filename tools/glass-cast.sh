#!/bin/sh
# Let the mirror take a cast (see ../CAST.md). Nothing about this is part of a deploy: a mirror that
# hasn't asked for casting advertises nothing, so nobody can find it — this is how a household asks,
# and it touches the Pi as root, which a deploy never does.
#
#   tools/glass-cast.sh --check     what a sender needs and whether it's there
#   tools/glass-cast.sh --install   apt install the listener and open the ports it answers on
#
# --install asks for the Pi's password (sudo, over ssh -t). Afterwards turn the thing on in
# household/glassd.toml — [cast] enabled = true — and deploy: the mirror's name appears in a phone's
# AirPlay list, and the first time a device picks it a code comes up on the glass to type.
#
# --check is read-only and safe to run any time, including on a mirror that never asked for this.
set -eu
cd "$(dirname "$0")/.."
host=${GLASS_HOST:-fj@glass-pi.local}
mode=${1:---check}

# What the listener answers on: 7000 is the AirPlay port and it takes three (tcp and udp).
PORTS="7000/udp 7000/tcp 7001/udp 7001/tcp 7002/udp 7002/tcp"

case $mode in
  --check)
    ssh -o ConnectTimeout=6 "$host" '
      ok=0; bad=0
      say() { printf "  %-42s %s\n" "$1" "$2"; }
      echo "on '"$host"':"
      if command -v uxplay >/dev/null; then say "listener" "$(uxplay -V 2>&1 | head -1)"; else say "listener" "NOT INSTALLED (tools/glass-cast.sh --install)"; bad=$((bad+1)); fi
      if [ "$(systemctl is-active avahi-daemon 2>/dev/null)" = active ]; then say "mDNS (a phone finds it by name)" "announced"; else say "mDNS (a phone finds it by name)" "NOT RUNNING — nothing will show up in a picker"; bad=$((bad+1)); fi
      command -v ufw >/dev/null || { say "firewall" "none installed; fine"; }
      if ufw status 2>/dev/null | grep -q "^7000"; then say "firewall" "7000-7002 open"; else say "firewall" "7000-7002 not open (a sender gets nowhere to connect)"; bad=$((bad+1)); fi
      wayland=$([ -n "${XDG_RUNTIME_DIR:-}" ] && [ -S "$XDG_RUNTIME_DIR/wayland-0" ] && echo yes || echo no)
      say "wayland socket for its window" "$wayland"
      grep -q "^\[cast\]" ~/glass/household/glassd.toml 2>/dev/null || true
      if grep -A3 "^\[cast\]" ~/glass/household/glassd.toml 2>/dev/null | grep -q "enabled = true"; then say "household config" "on"
      elif grep -A3 "^\[cast\]" ~/glass/glassd.toml 2>/dev/null | grep -q "enabled = true"; then say "config" "on"
      else say "config" "off ([cast] enabled = true in household/glassd.toml, then deploy)"; fi
      if ss -ltn 2>/dev/null | grep -q ":7000"; then say "listening now" "yes — senders can connect"; else say "listening now" "no"; fi
      echo
      [ $bad -eq 0 ] && echo "ready: a phone should list this mirror." || echo "missing $bad thing(s) above."
      exit 0'
    ;;
  --install)
    # The ports are opened before the package, so a listener that comes up on the restart of glassd
    # partway through isn't unreachable for a minute; nothing is reopened if it's already open.
    ssh -t "$host" "
      set -e
      for p in $PORTS; do
        ufw status 2>/dev/null | grep -q \"^\$p \" || sudo ufw allow \$p comment 'AirPlay receiver'
      done
      command -v uxplay >/dev/null && { echo 'uxplay is already installed.'; exit 0; }
      sudo apt-get update
      sudo apt-get install -y uxplay
      uxplay -V 2>&1 | head -1
      echo
      echo 'Installed. Turn it on: [cast] enabled = true in household/glassd.toml, then tools/glass-deploy.sh.'
      echo 'Then the mirror shows up in a phone's AirPlay list; the first cast shows a code on the glass.'"
    ;;
  *)
    echo "usage: tools/glass-cast.sh [--check|--install]"; exit 2
    ;;
esac
