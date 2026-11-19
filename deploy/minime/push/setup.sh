#!/usr/bin/env bash
# Push messages: starts `pothole-push` on minime, which tells phones the moment a state has a newer file (push.py).
# Needs the Firebase project's service account key (NEXT-STEPS.md says where to get it). From the repo root, Git Bash:
#   bash deploy/minime/push/setup.sh path/to/service-account.json     copy the key (mode 600, never printed), start it
#   bash deploy/minime/push/setup.sh try OK                           send Oklahoma's current number once
#   bash deploy/minime/push/setup.sh log                              its last lines
#   bash deploy/minime/push/setup.sh stop                             stop and remove it (the key stays on minime)
# The container reads packd's folder and the key read-only and has no port open.
set -euo pipefail
host="${POTHOLE_MINIME:-joe@10.10.10.10}"
here="$(cd "$(dirname "$0")" && pwd)"
run='docker run --rm -v pothole-rs-live:/data:ro -v $HOME/docker/pothole-push:/push:ro python:3.12-alpine python /push/push.py'
case "${1:-}" in
  try) ssh "$host" "$run --send ${2:?a state, such as OK}" ;;
  log) ssh "$host" 'docker logs --tail 20 pothole-push' ;;
  stop) ssh "$host" 'docker rm -f pothole-push' ;;
  "") echo "usage: $0 SERVICE_ACCOUNT.json | try ST | log | stop"; exit 1 ;;
  *)
    [ -f "$1" ] || { echo "$1: no such file"; exit 1; }
    ssh "$host" 'mkdir -p ~/docker/pothole-push && chmod 700 ~/docker/pothole-push'
    ssh "$host" 'umask 077 && cat > ~/docker/pothole-push/key.json' < "$1"
    scp -q "$here/push.py" "$host:docker/pothole-push/push.py"
    ssh "$host" 'docker rm -f pothole-push >/dev/null 2>&1 || true; docker run -d --name pothole-push --restart unless-stopped \
      -v pothole-rs-live:/data:ro -v $HOME/docker/pothole-push:/push:ro python:3.12-alpine python /push/push.py >/dev/null \
      && sleep 3 && docker logs --tail 5 pothole-push'
    ;;
esac
