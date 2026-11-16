#!/usr/bin/env bash
# Builds fetcherd, packd and pothole-cli from this checkout on minime and swaps pothole-fetcherd and pothole-packd onto
# the new image, keeping each container's settings (environment, volumes, network, process namespace, restart policy,
# command) as they are; only the image changes. Run from the repo root in Git Bash:
#   bash deploy/minime/deploy-rs.sh [tag] [--packd-only] [--no-build] [--env NAME=VALUE ...]
#   (default tag: the commit, e.g. pothole-fetcherd:ca2decc)
# --packd-only: only pothole-packd is recreated. fetcherd keeps running, so no refresh is cut off (packd only reads the
#   store and writes the state files; its settings, such as POTHOLE_DELTA_LEVEL and POTHOLE_DELTAS, take effect).
# --no-build: use the image `tag` already on minime (with --env, to change a setting only).
# --env NAME=VALUE: set or replace that environment variable in the recreated containers.
# Needs the pothole-rs-build image on minime (rs/Dockerfile.build). The old image stays, for going back:
#   the script prints the command that puts the containers back on it.
set -euo pipefail
host=joe@10.10.10.10
tag=""
packd_only=0
build=1
envs=()
while [ $# -gt 0 ]; do
  case "$1" in
    --packd-only) packd_only=1 ;;
    --no-build) build=0 ;;
    --env) shift; envs+=("$1") ;;
    *) tag="$1" ;;
  esac
  shift
done
tag="${tag:-$(git rev-parse --short HEAD)}"
image="pothole-fetcherd:$tag"
if [ "$build" = 1 ]; then
  echo "building $image on minime"
  # Paths as tar names them ("rs/target"; "./rs/target" never matched and sent the 20+ GB build folder).
  tar --exclude=rs/target --exclude=rs/android/app/build --exclude=rs/android/build --exclude=rs/android/.gradle     --exclude=rs/android/app/src/main/jniLibs -czf - rs | ssh "$host" "mkdir -p ~/docker/pothole-rs && docker run --rm -i --cpus 4 \
    -v pothole-rs-cargo:/usr/local/cargo/registry -v pothole-rs-target:/w/rs/target -v \$HOME/docker/pothole-rs:/out \
    pothole-rs-build sh -c 'mkdir -p /w && tar xzf - -C /w && cd /w/rs && cargo build --release -p fetcherd -p packd -p pothole-cli \
    && cp target/release/fetcherd target/release/packd target/release/pothole-cli /out/'"
  scp deploy/minime/fetcherd/Dockerfile "$host:docker/pothole-rs/Dockerfile"
  ssh "$host" "docker build -q -t $image ~/docker/pothole-rs"
fi

# Recreate a container on the new image with its own settings, read from docker inspect (nothing printed).
ssh "$host" "python3 - $image $packd_only ${envs[*]:-}" <<'PY'
import json, subprocess, sys
image, packd_only = sys.argv[1], sys.argv[2] == "1"
overrides = dict(e.split("=", 1) for e in sys.argv[3:] if "=" in e)

def recreate(name):
    c = json.loads(subprocess.check_output(["docker", "inspect", name]))[0]
    cfg, host = c["Config"], c["HostConfig"]
    old = cfg["Image"]
    args = ["docker", "run", "-d", "--name", name]
    env = [e for e in (cfg.get("Env") or []) if e.split("=", 1)[0] not in overrides]
    env += [f"{k}={v}" for k, v in overrides.items()]
    for e in env:
        args += ["-e", e]
    for m in c.get("Mounts") or []:
        src = m["Name"] if m["Type"] == "volume" else m["Source"]
        args += ["-v", f'{src}:{m["Destination"]}' + ("" if m.get("RW", True) else ":ro")]
    if host.get("NetworkMode") and host["NetworkMode"] != "default":
        args += ["--network", host["NetworkMode"]]
    if host.get("PidMode"):
        pid = host["PidMode"]
        if pid.startswith("container:"):
            # Docker keeps the container's id here; use the name, since the container is new.
            pid = "container:pothole-fetcherd"
        args += ["--pid", pid]
    pol = (host.get("RestartPolicy") or {}).get("Name")
    if pol and pol != "no":
        args += ["--restart", pol]
    args += [image] + (cfg.get("Cmd") or [])
    subprocess.check_call(["docker", "stop", "-t", "60", name], stdout=subprocess.DEVNULL)
    subprocess.check_call(["docker", "rm", name], stdout=subprocess.DEVNULL)
    subprocess.check_call(args, stdout=subprocess.DEVNULL)
    print(f"{name}: {old} -> {image}" + (f" with {', '.join(overrides)} set" if overrides else ""))
    return old

if packd_only:
    old = recreate("pothole-packd")
else:
    # packd reads fetcherd's store from fetcherd's process namespace: stop it first, start it after.
    subprocess.check_call(["docker", "stop", "-t", "60", "pothole-packd"], stdout=subprocess.DEVNULL)
    old = recreate("pothole-fetcherd")
    recreate("pothole-packd")
print(f"to go back: run this script's recreate step with image {old}")
PY
sleep 20
ssh "$host" 'docker ps --filter name=pothole- --format "{{.Names}}\t{{.Image}}\t{{.Status}}"; curl -s -m 5 http://127.0.0.1:8390/ | head -c 300; echo; docker logs --tail 5 pothole-packd 2>&1'
