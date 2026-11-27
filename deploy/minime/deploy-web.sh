#!/usr/bin/env bash
# Builds webd (potHole in a web browser, rs/bins/webd) from this checkout on minime and runs it as pothole-web: on the
# pothole_default network, where Caddy reaches it as pothole-web:8080 (https://pothole.minijoe.dev/web/), with packd's
# state files read-only and a volume of its own (pothole-web-cache) for the unpacked files. Only pothole-web is
# replaced; fetcherd, packd and the rest keep running. Run from the repo root in Git Bash:
#   bash deploy/minime/deploy-web.sh [tag] [--no-build]
#   (default tag: the commit, e.g. pothole-web:ca2decc)
# --no-build: use the image `tag` already on minime.
# The old image stays, for going back: bash deploy/minime/deploy-web.sh --no-build <old tag>
set -euo pipefail
host=joe@10.10.10.10
tag=""
build=1
while [ $# -gt 0 ]; do
  case "$1" in
    --no-build) build=0 ;;
    *) tag="$1" ;;
  esac
  shift
done
tag="${tag:-$(git rev-parse --short HEAD)}"
image="pothole-web:$tag"
if [ "$build" = 1 ]; then
  echo "building $image on minime"
  tar --exclude=rs/target --exclude=rs/android/app/build --exclude=rs/android/build --exclude=rs/android/.gradle     --exclude=rs/android/app/src/main/jniLibs -czf - rs | ssh "$host" "mkdir -p ~/docker/pothole-web && docker run --rm -i --cpus 3 \
    -v pothole-rs-cargo:/usr/local/cargo/registry -v pothole-rs-target:/w/rs/target -v \$HOME/docker/pothole-web:/out \
    pothole-rs-build sh -c 'mkdir -p /w && tar xzf - -C /w && cd /w/rs && cargo build --release -p webd && cp target/release/webd /out/'"
  scp deploy/minime/web/Dockerfile "$host:docker/pothole-web/Dockerfile"
  ssh "$host" "docker build -q -t $image ~/docker/pothole-web"
fi
# The cache volume belongs to the container's user (nobody), which can't write a new volume's root.
ssh "$host" "docker volume create pothole-web-cache >/dev/null && docker run --rm -v pothole-web-cache:/cache debian:trixie-slim chown 65534:65534 /cache \
  && (docker rm -f pothole-web >/dev/null 2>&1 || true) \
  && docker run -d --name pothole-web --restart unless-stopped --network pothole_default --cpus 1.5 --memory 4g \
     -v pothole-rs-live:/data:ro -v pothole-web-cache:/cache $image >/dev/null \
  && echo 'pothole-web on $image'"
