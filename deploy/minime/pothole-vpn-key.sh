#!/usr/bin/env bash
# Puts potHole's own ProtonVPN WireGuard key on minime and moves Leafly's lane 2 onto it.
# Run from the repo root in Git Bash:   bash deploy/minime/pothole-vpn-key.sh <path to the potHole .conf from Proton>
#
# Why: lane 2 shared the media stack's key on a second connection (2026-11-27) and the two fought: the media VPN's
# forwarded port changed every minute and lane 2 lost a connection about every 65 s. A key of its own is its own
# session. The script:
#   1. reads PrivateKey and Address from the .conf (never printed), and refuses the media stack's own key;
#   2. writes them to minime's ~/docker/pothole-vpn/.env (the old one kept as .env.bak-<time>);
#   3. starts pothole-vpn (pinned to US-IL#249, proxy on 127.0.0.1:8889) and checks its address;
#   4. watches the media VPN's forwarded port for 3 minutes, and if it moves, stops pothole-vpn and leaves lane 2
#      where it was;
#   5. moves lane 2 onto it (POTHOLE_LANE2_VIA=http://127.0.0.1:8889; fetcherd keeps its image).
# Going back: ssh joe@10.10.10.10 'cd ~/docker/pothole-vpn && docker compose stop && docker update --restart=no pothole-vpn'
#   and bash deploy/minime/deploy-rs.sh <tag> --no-build --env POTHOLE_LANE2_VIA=http://127.0.0.1:8888
set -euo pipefail
host=joe@10.10.10.10
conf="${1:?the .conf file from Proton}"
[ -f "$conf" ] || { echo "no file at $conf"; exit 1; }

key=$(sed -nE 's/^[[:space:]]*PrivateKey[[:space:]]*=[[:space:]]*([A-Za-z0-9+/=]+)[[:space:]]*$/\1/p' "$conf" | head -1)
addr=$(sed -nE 's/^[[:space:]]*Address[[:space:]]*=[[:space:]]*([0-9./]+).*$/\1/p' "$conf" | head -1)
endpoint=$(sed -nE 's/^[[:space:]]*Endpoint[[:space:]]*=[[:space:]]*([^[:space:]]+).*$/\1/p' "$conf" | head -1)
[ ${#key} -eq 44 ] || { echo "no WireGuard PrivateKey found in $conf"; exit 1; }
[ -n "$addr" ] || { echo "no Address found in $conf"; exit 1; }
echo "config read: address $addr, endpoint ${endpoint:-none} (the container picks US-IL#249 itself)"

# The media stack's key must not be used twice (compared on minime, by hash; neither key is shown).
same=$(printf '%s' "$key" | ssh "$host" 'theirs=$(sed -n "s/^WIREGUARD_PRIVATE_KEY=//p" ~/docker/gluetun/.env | tr -d "\r\n"); mine=$(cat); [ "$theirs" = "$mine" ] && echo same || echo different')
[ "$same" = different ] || { echo "that is the media stack's key; make a new config in Proton for potHole"; exit 1; }

printf 'WIREGUARD_PRIVATE_KEY=%s\nWIREGUARD_ADDRESSES=%s\n' "$key" "$addr" | ssh "$host" '
  set -e; cd ~/docker/pothole-vpn; umask 077
  [ -f .env ] && cp .env ".env.bak-$(date -u +%Y%m%dT%H%M%SZ)"
  cat > .env.new && mv .env.new .env
  sed -i "/WIREGUARD_MTU/d" docker-compose.yml'
unset key
echo "key written to minime ~/docker/pothole-vpn/.env"

before=$(ssh "$host" 'docker exec gluetun cat /tmp/gluetun/forwarded_port')
since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
echo "media VPN port before: $before"
ssh "$host" 'cd ~/docker/pothole-vpn && docker update --restart=unless-stopped pothole-vpn >/dev/null 2>&1 || true; docker compose up -d 2>&1 | tail -1
  for i in $(seq 1 24); do docker inspect pothole-vpn --format "{{.State.Health.Status}}" | grep -qx healthy && break; sleep 5; done
  echo "pothole-vpn: $(docker inspect pothole-vpn --format "{{.State.Health.Status}}"), address $(curl -s -m 15 -x http://127.0.0.1:8889 https://ipinfo.io/ip)"'

echo "watching the media VPN's port for 3 minutes"
sleep 180
moved=$(ssh "$host" "docker logs --since $since gluetun 2>&1 | grep -c 'port forwarded is' || true")
after=$(ssh "$host" 'docker exec gluetun cat /tmp/gluetun/forwarded_port')
if [ "$moved" != 0 ] || [ "$after" != "$before" ]; then
  echo "the media VPN's port moved ($before to $after, $moved changes): stopping pothole-vpn, lane 2 unchanged"
  ssh "$host" 'cd ~/docker/pothole-vpn && docker compose stop 2>&1 | tail -1; docker update --restart=no pothole-vpn >/dev/null'
  exit 1
fi
echo "media VPN port held at $after"

tag=$(ssh "$host" 'docker inspect pothole-fetcherd --format "{{.Config.Image}}"' | sed 's/.*://')
bash deploy/minime/deploy-rs.sh "$tag" --no-build --env POTHOLE_LANE2_VIA=http://127.0.0.1:8889 | tail -1
echo "lane 2 now goes by pothole-vpn. Check with: ssh $host 'python3 /tmp/lanestats.py <first run> 99999 -v'"
