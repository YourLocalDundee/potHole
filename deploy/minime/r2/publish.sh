#!/usr/bin/env bash
# Stage 6: hosting the state files on Cloudflare R2 (free egress), so phones download from Cloudflare and minime's
# 50 Mbps upload stops being the limit. minime keeps fetching and packing; this copies packd's folder to the bucket.
#
# Once, on minime (Joseph's Cloudflare account: R2 > Create bucket "pothole-states", then R2 > Manage API tokens >
# "Object Read & Write" for that bucket; R2's settings give the S3 endpoint; a public address for the bucket, either its
# r2.dev one or a custom domain on a Cloudflare zone):
#   bash deploy/minime/r2/publish.sh setup ACCOUNT_ID ACCESS_KEY_ID SECRET_ACCESS_KEY
# writes ~/docker/pothole-r2/rclone.conf (mode 600, never printed) and starts the `pothole-r2` container, which syncs
# every 5 minutes. Then build the app with the bucket's public address:
#   POTHOLE_HOSTED_URL=https://<public address>/ bash rs/android/build.sh
# Phones ask the bucket first and fall back to minime (crates/ffi/src/updates.rs, HOSTED_URL).
#
# Order matters: new files go up first, index.json last, then files no longer listed are deleted, so a phone never
# reads an index that names a file not there yet.
set -euo pipefail
host="${POTHOLE_MINIME:-joe@10.10.10.10}"
case "${1:-}" in
  setup)
    [ $# -eq 4 ] || { echo "usage: $0 setup ACCOUNT_ID ACCESS_KEY_ID SECRET_ACCESS_KEY"; exit 1; }
    ssh "$host" "mkdir -p ~/docker/pothole-r2 && umask 077 && cat > ~/docker/pothole-r2/rclone.conf" <<CONF
[r2]
type = s3
provider = Cloudflare
access_key_id = $3
secret_access_key = $4
endpoint = https://$2.r2.cloudflarestorage.com
acl = private
no_check_bucket = true
CONF
    ssh "$host" 'docker rm -f pothole-r2 >/dev/null 2>&1 || true; docker run -d --name pothole-r2 --restart unless-stopped \
      -v pothole-rs-live:/data:ro -v ~/docker/pothole-r2:/config/rclone --entrypoint sh rclone/rclone:1.71 -c "
      while true; do
        rclone copy /data/states r2:pothole-states --exclude index.json --exclude \"*/index.json\" --checksum --transfers 4 &&
        rclone copy /data/states r2:pothole-states --include index.json --include \"*/index.json\" --checksum &&
        rclone sync /data/states r2:pothole-states --checksum --transfers 4
        sleep 300
      done"'
    echo "pothole-r2 started; its log: ssh $host docker logs --tail 20 pothole-r2"
    ;;
  *) echo "usage: $0 setup ACCOUNT_ID ACCESS_KEY_ID SECRET_ACCESS_KEY"; exit 1 ;;
esac
