#!/bin/sh
# Let the mirror take a cast (see ../CAST.md). Nothing about this is part of a deploy: a mirror that
# hasn't asked for casting advertises nothing, so nobody can find it — this is how a household asks,
# and the install touches the Pi as root, which a deploy never does.
#
#   tools/glass-cast.sh --check     what a sender needs and whether it's there (read-only)
#   tools/glass-cast.sh --install   apt install the listener, open the ports if there's a firewall,
#                                   and restart glassd if the mirror already asks for casting
#
# --install asks for the Pi's password (sudo, over ssh -t). To turn it on first, say so in
# household/glassd.toml — [cast] enabled = true — and deploy: the mirror's name then appears in a
# phone's AirPlay list, and the first time a device picks it, a code comes up on the glass to type.
#
# Both halves run the remote script through stdin rather than as one quoted argument, because they
# need grep patterns and both kinds of quote in the same line. -t still gives sudo a terminal to ask
# for a password in.
set -eu
cd "$(dirname "$0")/.."
host=${GLASS_HOST:-fj@glass-pi.local}
mode=${1:---check}

case $mode in
  --check)
    ssh -o ConnectTimeout=6 "$host" sh -s -- "$host" <<'REMOTE'
      host=$1
      bad=0
      say() { printf "  %-46s %s\n" "$1" "$2"; }
      # Whether the mirror asks for casting, in the config glassd actually reads: its own file, with
      # the household's overlay beside it. Eight lines is generous — no config we ship puts an
      # `enabled` under [cast.airplay], so it can't be mistaken for the section's own.
      asks() {
        grep -A8 '^\[cast\]' ~/glass/glassd/glassd.toml ~/glass/household/glassd.toml 2>/dev/null |
          grep -q 'enabled = true'
      }
      echo "on $host:"
      if command -v uxplay >/dev/null 2>&1; then
        say "listener" "$(uxplay -v 2>&1 | head -1)"
      else
        say "listener" "NOT INSTALLED (tools/glass-cast.sh --install)"
        bad=$((bad + 1))
      fi
      if [ "$(systemctl is-active avahi-daemon 2>/dev/null)" = active ]; then
        say "mDNS, so a phone finds it by name" "announcing"
      else
        say "mDNS, so a phone finds it by name" "NOT RUNNING - nothing will appear in a picker"
        bad=$((bad + 1))
      fi
      # Most home Pis run no firewall at all; reporting ports that were never shut would be noise.
      if ! command -v ufw >/dev/null 2>&1; then
        say "firewall" "none installed, so 7000-7002 are reachable"
      elif ufw status 2>/dev/null | grep -q '^7000/udp'; then
        say "firewall" "7000-7002 open"
      else
        say "firewall" "7000-7002 not open (a sender has nowhere to connect)"
        bad=$((bad + 1))
      fi
      if asks; then
        say "config" "on"
      else
        say "config" "off ([cast] enabled = true in household/glassd.toml, then deploy)"
      fi
      # 7001 is the one a sender connects to first; 7000 only opens once a picture is coming.
      if ss -ltn 2>/dev/null | grep -q ':7001 '; then
        say "listening now" "yes - senders can connect"
      else
        say "listening now" "NO (glassd looks for the listener when it starts: restart it)"
        bad=$((bad + 1))
      fi
      # And in glassd's own words, from the line it writes when it goes looking for the listener:
      # whatever came after "cast:", with the timestamp and level left behind.
      last=$(grep -a 'glassd::cast' ~/glass/glassd/logs/glassd.log 2>/dev/null | tail -1)
      [ -n "$last" ] && say "glassd said" "${last##*cast: }"
      echo
      if [ $bad -eq 0 ]; then
        echo "ready: a phone should list this mirror in its AirPlay or screen-mirroring menu."
      else
        echo "missing $bad thing(s) above."
      fi
      exit 0
REMOTE
    ;;
  --install)
    ssh -t "$host" sh <<'REMOTE'
      set -e
      if command -v uxplay >/dev/null 2>&1; then
        echo 'The listener is already installed.'
      else
        sudo apt-get update && sudo apt-get install -y uxplay && uxplay -v 2>&1 | head -1
      fi
      # A firewall only gets touched if there is one.
      if command -v ufw >/dev/null 2>&1; then
        for p in 7000/udp 7000/tcp 7001/udp 7001/tcp 7002/udp 7002/tcp; do
          ufw status 2>/dev/null | grep -q "^$p " || sudo ufw allow "$p" comment 'AirPlay receiver'
        done
      else
        echo 'No firewall on this machine, so there are no ports to open.'
      fi
      # glassd looks for the listener when it starts, so an install that lands after the mirror
      # already asked for casting needs one restart to be noticed.
      if grep -A8 '^\[cast\]' ~/glass/glassd/glassd.toml ~/glass/household/glassd.toml 2>/dev/null |
          grep -q 'enabled = true'; then
        systemctl --user restart glassd
        sleep 3
        if systemctl --user is-active --quiet glassd; then
          echo 'glassd restarted and is listening: a phone should list the mirror now.'
        else
          echo 'glassd did not come back up: systemctl --user status glassd'
          exit 1
        fi
      else
        echo 'Next: [cast] enabled = true in household/glassd.toml, then tools/glass-deploy.sh.'
      fi
      echo 'The first cast from a device puts a code on the glass to type into the phone, once, ever.'
REMOTE
    ;;
  *)
    echo "usage: tools/glass-cast.sh [--check|--install]"
    exit 2
    ;;
esac
