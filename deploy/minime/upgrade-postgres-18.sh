#!/usr/bin/env bash
# Moves potHole's database from Postgres 16 + PostGIS 3.4 to Postgres 18 + PostGIS 3.6 (Joseph, 2026-10-18: "do all the
# major upgrades for all the packages for everything"). Done 2026-10-18 (a 750 MB dump; counts matched; Postgres 18.6,
# PostGIS 3.6.4). Run on minime, once:
#   bash ~/docker/pothole/upgrade-postgres-18.sh
# What it does:
#   1. stops the refresh worker (refreshes pick up where they left off afterwards; the site keeps answering);
#   2. dumps the database into the backups folder (also a fresh backup);
#   3. restores it into a new Postgres 18 container on a new volume, pothole_pgdata18;
#   4. checks the copy, then points docker-compose.yml's db at it and restarts everything (about a minute down).
# The old volume, pothole_pgdata, is kept: to go back, restore the old compose file (docker-compose.yml.pg16) and
# run `docker compose up -d`.
set -euo pipefail
cd ~/docker/pothole
NEW_IMAGE=postgis/postgis:18-3.6
STAMP=$(date +%Y%m%d-%H%M)
DUMP=/srv/media/backups/pothole/pothole-before-pg18-$STAMP.dump
PW=$(grep '^POTHOLE_DB_PASSWORD=' .env | cut -d= -f2-)

echo "Pulling $NEW_IMAGE..."
docker pull -q "$NEW_IMAGE"

echo "Stopping the refresh worker..."
docker compose stop worker

echo "Dumping the database to $DUMP..."
docker compose exec -T db pg_dump -U pothole -d pothole -Fc > "$DUMP"
ls -l "$DUMP"

echo "Starting Postgres 18 on a new volume..."
docker rm -f pothole-db18 2>/dev/null || true
docker volume create pothole_pgdata18 > /dev/null
docker run -d --name pothole-db18 -e POSTGRES_USER=pothole -e POSTGRES_PASSWORD="$PW" -e POSTGRES_DB=pothole \
  -v pothole_pgdata18:/var/lib/postgresql "$NEW_IMAGE" > /dev/null
until docker exec pothole-db18 pg_isready -U pothole -d pothole > /dev/null 2>&1; do sleep 2; done
sleep 5  # the image's first-start scripts restart the server once
until docker exec pothole-db18 pg_isready -U pothole -d pothole > /dev/null 2>&1; do sleep 2; done

echo "Restoring (an empty database, so the dump creates its own extensions)..."
docker exec pothole-db18 dropdb -U pothole pothole
docker exec pothole-db18 createdb -U pothole pothole
docker cp "$DUMP" pothole-db18:/tmp/pothole.dump
docker exec pothole-db18 pg_restore -U pothole -d pothole --no-owner -j 4 /tmp/pothole.dump
docker exec pothole-db18 rm /tmp/pothole.dump
docker exec pothole-db18 psql -U pothole -d pothole -qc "ANALYZE"

echo "Checking the copy..."
q="SELECT (SELECT count(*) FROM stores), (SELECT count(*) FROM menu_items), (SELECT count(*) FROM prices), (SELECT count(*) FROM refresh_areas), (SELECT count(*) FROM store_sources)"
OLD=$(docker compose exec -T db psql -U pothole -d pothole -Atc "$q" </dev/null)
NEW=$(docker exec pothole-db18 psql -U pothole -d pothole -Atc "$q")
echo "  Postgres 16: $OLD"
echo "  Postgres 18: $NEW"
if [ "$OLD" != "$NEW" ]; then
  echo "The copy doesn't match; nothing switched. The worker is stopped: docker compose start worker"
  exit 1
fi
docker exec pothole-db18 psql -U pothole -d pothole -Atc "SELECT 'PostGIS ' || postgis_lib_version() || ' on ' || version()"
docker rm -f pothole-db18 > /dev/null

echo "Switching docker-compose.yml to Postgres 18..."
cp docker-compose.yml docker-compose.yml.pg16
sed -i "s|image: postgis/postgis:16-3.4|image: $NEW_IMAGE|; s|      - pgdata:/var/lib/postgresql/data|      - pgdata18:/var/lib/postgresql|" docker-compose.yml
grep -q '^  pgdata18:' docker-compose.yml || sed -i 's|^  pgdata:$|  pgdata:\n  pgdata18:|' docker-compose.yml
docker compose up -d
until docker compose exec -T db pg_isready -U pothole > /dev/null 2>&1; do sleep 2; done
docker compose exec -T db psql -U pothole -d pothole -Atc "SELECT version()"
docker ps --filter name=pothole --format "{{.Names}} {{.Status}}"
echo "Done. The old database is still in the volume pothole_pgdata."
