#!/usr/bin/env bash
# Builds fetcherd, packd and pothole-cli from this checkout on minime and swaps pothole-fetcherd and pothole-packd onto
# the new image, keeping each container's settings (environment, volumes, network, process namespace, restart policy,
# command) as they are; only the image changes. Run from the repo root in Git Bash:
#   bash deploy/minime/deploy-rs.sh [tag]        (default tag: the commit, e.g. pothole-fetcherd:ca2decc)
# Needs the pothole-rs-build image on minime (rs/Dockerfile.build). The old image stays, for going back:
#   the script prints the command that puts the containers back on it.
set -euo pipefail
host=joe@10.10.10.10
tag="${1:-$(git rev-parse --short HEAD)}"
image="pothole-fetcherd:$tag"
echo "building $image on minime"
tar --exclude=./rs/target -czf - rs | ssh "$host" "mkdir -p ~/docker/pothole-rs && docker run --rm -i --cpus 4 \
  -v pothole-rs-cargo:/usr/local/cargo/registry -v pothole-rs-target:/w/rs/target -v \$HOME/docker/pothole-rs:/out \
  pothole-rs-build sh -c 'mkdir -p /w && tar xzf - -C /w && cd /w/rs && cargo build --release -p fetcherd -p packd -p pothole-cli \
  && cp target/release/fetcherd target/release/packd target/release/pothole-cli /out/'"
scp deploy/minime/fetcherd/Dockerfile "$host:docker/pothole-rs/Dockerfile"
ssh "$host" "docker build -q -t $image ~/docker/pothole-rs"

# Recreate a container on the new image with its own settings, read from docker inspect (nothing printed).
ssh "$host" "python3 - $image" <<'PY'
import json, subprocess, sys
image = sys.argv[1]

def recreate(name):
    c = json.loads(subprocess.check_output(["docker", "inspect", name]))[0]
    cfg, host = c["Config"], c["HostConfig"]
    old = cfg["Image"]
    args = ["docker", "run", "-d", "--name", name]
    for e in cfg.get("Env") or []:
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
    print(f"{name}: {old} -> {image}")
    return old

# packd reads fetcherd's store from fetcherd's process namespace: stop it first, start it after.
subprocess.check_call(["docker", "stop", "-t", "60", "pothole-packd"], stdout=subprocess.DEVNULL)
old = recreate("pothole-fetcherd")
recreate("pothole-packd")
print(f"to go back: run this script's recreate step with image {old}")
PY
sleep 20
ssh "$host" 'docker ps --filter name=pothole- --format "{{.Names}}\t{{.Image}}\t{{.Status}}"; curl -s -m 5 http://127.0.0.1:8390/ | head -c 300; echo; docker logs --tail 5 pothole-packd 2>&1'
