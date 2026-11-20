#!/usr/bin/env bash
# Rebuilds minime's price store into a fresh copy and takes it into use (store::rebuild, HANDOFF.md 2026-11-20):
# every table written in key order so its pages are full, and items off their menus for 3+ days (with their prices,
# history and the texts only they use) in the _off tables refreshes don't read. Nothing is dropped: the copy's row
# counts are checked against the old store's, table by table, before it's swapped in.
#
#   bash deploy/minime/rebuild-store.sh          (from the repo root in Git Bash)
#
# Refreshes stop while it runs (about 10 to 20 minutes; phones keep their state files, pothole-states serves them).
# The old store stays as /data/lmdb-before-rebuild-<stamp> in the pothole-rs-live volume, for going back; it's
# 21 GB, and removing it later is Joseph's call. Going back: stop both engines, swap the folders back, start them.
set -euo pipefail
host=joe@10.10.10.10
image=$(ssh "$host" "docker inspect -f '{{.Config.Image}}' pothole-fetcherd")
stamp=$(date +%Y%m%d-%H%M)
echo "rebuilding the store with $image (old store kept as lmdb-before-rebuild-$stamp)"
ssh "$host" "bash -s" <<EOF
set -uo pipefail
docker stop pothole-packd pothole-fetcherd >/dev/null
docker run --rm -v pothole-rs-live:/data --entrypoint sh $image -c '
  set -e
  if [ -e /data/lmdb-new ]; then echo "/data/lmdb-new is there from an earlier try: look at it first"; exit 1; fi
  /usr/local/bin/pothole-cli rebuild /data/lmdb /data/lmdb-new
  mv /data/lmdb /data/lmdb-before-rebuild-$stamp
  mv /data/lmdb-new /data/lmdb
  echo "swapped: /data/lmdb is the rebuilt store"
'
done=\$?
# The engines start again either way: on the rebuilt store, or on the old one if the rebuild or its check failed.
docker start pothole-fetcherd >/dev/null && docker start pothole-packd >/dev/null
docker ps --filter name=pothole- --format '{{.Names}} {{.Status}}'
exit \$done
EOF
