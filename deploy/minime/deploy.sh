#!/usr/bin/env bash
# Puts the current project on minime (the Bun server, deploy/bun): sends the source straight into `docker build`
# there (nothing is copied to disk on minime, and the PC doesn't need Docker), updates the compose file and restarts
# potHole's server. From the project folder, in Git Bash:
#   bash deploy/minime/deploy.sh
# Since the cutover (2026-11-06) the Bun worker no longer runs: fetcherd and packd refresh the data
# (deploy/minime/deploy-rs.sh), so only the server restarts. `--web` is still accepted and does the same.
set -euo pipefail
HOST="${MINIME:-joe@10.10.10.10}"
cd "$(dirname "$0")/../.."

echo "Building on minime..."
tar --exclude=./node_modules --exclude=./.next --exclude=./.cache --exclude=./release --exclude=./desktop/dist \
    --exclude=./desktop/app/node_modules --exclude=./mobile/node_modules --exclude=./mobile/android     --exclude=./mobile/dist --exclude=./mobile/dist-web --exclude=./valhalla --exclude=./testdata --exclude=./rs/target \
    --exclude=./research --exclude=./.env --exclude=./tsconfig.tsbuildinfo --exclude=./.git -czf - . \
  | ssh "$HOST" 'docker build -q -f deploy/bun/Dockerfile -t pothole-server:latest -'
scp -q deploy/minime/docker-compose.yml "$HOST:docker/pothole/docker-compose.yml"

echo "Restarting the server..."
ssh "$HOST" 'cd ~/docker/pothole && docker compose up -d --no-deps server && docker image prune -f > /dev/null && docker ps --filter name=pothole --format "{{.Names}} {{.Status}}"'
