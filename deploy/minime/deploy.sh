#!/usr/bin/env bash
# Puts the current project on minime (the Bun server, deploy/bun): sends the source straight into `docker build`
# there (nothing is copied
# to disk on minime, and the PC doesn't need Docker), updates the compose file, restarts potHole's server, waits for
# any refresh that's running, and restarts the refresh worker. From the project folder, in Git Bash:
#   bash deploy/minime/deploy.sh
# With --web, only the server (pages and API) restarts; the worker and its running refreshes are left alone, and keep
# the code they started with until a full deploy.
set -euo pipefail
WEB_ONLY=0
[ "${1:-}" = "--web" ] && WEB_ONLY=1
HOST="${MINIME:-joe@10.10.10.10}"
cd "$(dirname "$0")/../.."

echo "Building on minime..."
tar --exclude=./node_modules --exclude=./.next --exclude=./.cache --exclude=./release --exclude=./desktop/dist \
    --exclude=./desktop/app/node_modules --exclude=./mobile/node_modules --exclude=./mobile/android     --exclude=./mobile/dist --exclude=./mobile/dist-web --exclude=./valhalla --exclude=./testdata --exclude=./rs/target \
    --exclude=./research --exclude=./.env --exclude=./tsconfig.tsbuildinfo --exclude=./.git -czf - . \
  | ssh "$HOST" 'docker build -q -f deploy/bun/Dockerfile -t pothole-server:latest -'
scp -q deploy/minime/docker-compose.yml "$HOST:docker/pothole/docker-compose.yml"

# The refreshes run in the worker (PLAN-SCALE.md 1a), so the server restarts right away. The first time, when the
# server still runs the refreshes itself, it waits like the worker.
if ssh "$HOST" 'cd ~/docker/pothole && [ -n "$(docker compose ps -q worker 2>/dev/null)" ]'; then
  echo "Restarting the server..."
  ssh "$HOST" 'cd ~/docker/pothole && docker compose up -d --no-deps server'
  if [ "$WEB_ONLY" = 1 ]; then
    ssh "$HOST" 'docker ps --filter name=pothole --format "{{.Names}} {{.Status}}"'
    exit 0
  fi
fi
# A running refresh gets up to 15 minutes to finish; after that the restart cuts it off, and its area runs again
# (start.ts marks it failed).
echo "Waiting up to 15 minutes for a running refresh..."
for i in $(seq 1 30); do
  ssh "$HOST" 'curl -s -m 10 http://127.0.0.1:8380/api/refresh | python3 -c "import sys,json; sys.exit(0 if json.load(sys.stdin)[\"scheduler\"][\"running\"] is None else 1)" 2>/dev/null' && break
  sleep 30
done
ssh "$HOST" 'cd ~/docker/pothole && docker compose up -d && docker image prune -f > /dev/null && docker ps --filter name=pothole --format "{{.Names}} {{.Status}}"'
