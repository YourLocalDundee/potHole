#!/usr/bin/env bash
# A backup of potHole's database on minime by hand: a compressed pg_dump onto the media drive, which is a different
# disk from the one the database lives on. Keeps the last 14. The regular backups now come from the server itself,
# after each full refresh (deploy/bun/backup.ts); this was the 03:30 cron job before that (removed 2026-10-17).
# Restore: docker exec -i pothole-db-1 pg_restore -U pothole -d pothole --clean --if-exists < <file>.dump
set -euo pipefail
DIR=/srv/media/backups/pothole
KEEP=14
mkdir -p "$DIR"
out="$DIR/pothole-$(date +%F).dump"
docker exec pothole-db-1 pg_dump -U pothole -d pothole -Fc > "$out.part"
mv "$out.part" "$out"
ls -1t "$DIR"/pothole-*.dump | tail -n +$((KEEP + 1)) | xargs -r rm --
echo "$(date '+%F %T') saved $out ($(du -h "$out" | cut -f1))"
