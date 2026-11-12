#!/usr/bin/env python3
"""The map with no signal (HANDOFF.md, plan E1): cuts each state's map tiles out of Protomaps' newest daily planet build
(OpenStreetMap, ODbL) to zoom 13, as one PMTiles file a state, for the app's Settings > "Map with no signal".

On minime's host (needs python3 and docker; fetches the pmtiles tool once into ~/docker/pothole-maps/bin):
  python3 deploy/minime/maps/state-maps.py [ST ...]     (every state with a state file when none are named)
Each file is cut from the planet over HTTP range requests (only the state's tiles are read: Oklahoma about 70 MB),
then copied into packd's volume as states/maps/<ST>.pmtiles, which Caddy serves (packd prunes only inside each state's
own folder). Run it again monthly or so; roads change slowly. Boxes are the road tiles' (deploy/minime/roads).
"""
import json, os, re, shutil, subprocess, sys, tarfile, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.path.expanduser("~/docker/pothole-maps")
TOOL = os.path.join(WORK, "bin", "pmtiles")
VERSION = "1.31.2"
MAXZOOM = 13

def boxes():
    src = open(os.path.join(HERE, "..", "roads", "state-tiles.py")).read()
    block = src[src.index("BOXES = {"):]
    block = block[: block.index("}") + 1]
    ns = {}
    exec(block, ns)
    return ns["BOXES"]

def tool():
    if os.path.exists(TOOL):
        return
    os.makedirs(os.path.dirname(TOOL), exist_ok=True)
    url = f"https://github.com/protomaps/go-pmtiles/releases/download/v{VERSION}/go-pmtiles_{VERSION}_Linux_x86_64.tar.gz"
    tgz = os.path.join(WORK, "pmtiles.tar.gz")
    urllib.request.urlretrieve(url, tgz)
    with tarfile.open(tgz) as t:
        t.extract("pmtiles", os.path.dirname(TOOL))
    os.chmod(TOOL, 0o755)
    os.remove(tgz)

def newest_build():
    # Its host refuses Python's default user agent.
    req = urllib.request.Request("https://build-metadata.protomaps.dev/builds.json", headers={"User-Agent": "potHole map builder"})
    with urllib.request.urlopen(req) as r:
        builds = json.load(r)
    return "https://build.protomaps.com/" + builds[-1]["key"]

def states_with_files():
    out = subprocess.check_output(["docker", "exec", "pothole-packd", "ls", "/data/states"], text=True)
    return [s for s in out.split() if re.fullmatch(r"[A-Z]{2}", s)]

def main():
    tool()
    box = boxes()
    wanted = sys.argv[1:] or states_with_files()
    planet = newest_build()
    out = os.path.join(WORK, "out")
    os.makedirs(out, exist_ok=True)
    for st in wanted:
        a, b, c, d = box[st]
        dest = os.path.join(out, f"{st}.pmtiles")
        subprocess.check_call([TOOL, "extract", planet, dest, f"--bbox={b},{a},{d},{c}", f"--maxzoom={MAXZOOM}"])
        print(f"{st}: {os.path.getsize(dest) / 1e6:.1f} MB", flush=True)
    subprocess.check_call(["docker", "run", "--rm", "-v", f"{out}:/src:ro", "-v", "pothole-rs-live:/data", "debian:trixie-slim",
                           "sh", "-c", "mkdir -p /data/states/maps && cp /src/*.pmtiles /data/states/maps/ && cd /data/states/maps && "
                           # index.json: every state's map and its bytes, for the app's map picker.
                           "(echo '{'; first=1; for f in *.pmtiles; do [ $first = 1 ] || echo ','; first=0; "
                           "printf '\"%s\": %s' ${f%.pmtiles} $(stat -c %s $f); done; echo '}') > index.json.tmp && mv index.json.tmp index.json"])
    shutil.rmtree(out)
    print("served at https://pothole.minijoe.dev/states/maps/")

if __name__ == "__main__":
    main()
