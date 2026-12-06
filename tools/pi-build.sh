#!/bin/sh
# Build glassd for the mirror on this Mac, in an arm64 Debian trixie container (Docker on Apple
# Silicon runs it natively: ~10 s incremental, against ~2.5 min on the Pi, which also stutters
# any video while it compiles), then put the binary on the Pi and restart glassd.
#
#   tools/pi-build.sh              build, copy, restart
#   tools/pi-build.sh --no-restart
#   tools/pi-build.sh --build-only build glassd/target/glassd-pi-aarch64 and stop (for packaging)
#
# Source files (rules.toml, pixels.html...) still go over with the README's rsync; this only
# replaces target/release/glassd. The Pi's previous binary is kept as glassd.prev.
set -eu
cd "$(dirname "$0")/.."
host=${GLASS_HOST:-fj@glass-pi.local}

docker info >/dev/null 2>&1 || { echo "Docker isn't running (open -a Docker)"; exit 1; }
mkdir -p glassd/target    # a fresh clone has none; the binary lands here
# the whole repo is mounted: glassd includes ../vendor and ../household if there is one; target and the registry live in volumes
docker run --rm --platform linux/arm64 -v "$PWD":/src -w /src/glassd \
  -e GLASSD_HOUSEHOLD="$(git -C household rev-parse HEAD 2>/dev/null || true)" \
  -v glass-cargo-registry:/usr/local/cargo/registry -v glass-pi-target-$(git rev-parse --abbrev-ref HEAD | tr / -):/target -e CARGO_TARGET_DIR=/target \
  rust:1-trixie sh -c 'apt-get update -qq >/dev/null 2>&1; apt-get install -y -qq libasound2-dev pkg-config >/dev/null 2>&1;
    cargo build --release && cp /target/release/glassd /src/glassd/target/glassd-pi-aarch64'

[ "${1:-}" = "--build-only" ] && { echo "built glassd/target/glassd-pi-aarch64"; exit 0; }

scp -q glassd/target/glassd-pi-aarch64 "$host":glass/glassd/target/release/glassd.new
ssh "$host" 'cd ~/glass/glassd/target/release && { [ -f glassd ] && cp glassd glassd.prev || true; } && mv glassd.new glassd'
echo "glassd copied to $host"
if [ "${1:-}" != "--no-restart" ]; then
  ssh "$host" 'systemctl --user restart glassd && timeout 60 sh -c "until curl -sf localhost:8000/health >/dev/null; do sleep 1; done" && echo "glassd restarted"'
fi
