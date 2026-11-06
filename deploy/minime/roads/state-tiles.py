#!/usr/bin/env python3
"""Cuts each state's road tiles out of minime's whole-US Valhalla extract (PLAN-REWRITE.md "Routing and navigation"),
for valhalla-mobile on the phone (0.6.4 bundles Valhalla 3.9.1, the same as minime's valhalla-scripted:3.9.1).

Runs inside the valhalla container (it has python3 and valhalla_build_extract):
  docker exec valhalla-valhalla-1 python3 /custom_files/state-tiles.py OUT_DIR ST [ST ...]
A state takes every tile (all levels) that touches its box grown by MARGIN degrees, so trips that cross a nearby
state line still route. Each state becomes OUT_DIR/<ST>.tar.gz (valhalla_build_extract -e, with its index, gzipped so the phone unpacks it
as it downloads), and OUT_DIR/index.json gets its entry: the file, its bytes and sha256, the tar's bytes and sha256,
the tile count, the box and the source extract's date. The tar itself isn't kept. Then, on minime's host:
  docker run --rm -v ~/docker/valhalla/custom_files/state-roads:/src:ro -v pothole-rs-live:/data debian:trixie-slim     sh -c 'mkdir -p /data/states/roads && cp /src/*.tar.gz /data/states/roads/ && cp /src/index.json /data/states/roads/'
Caddy serves it as states/roads/ (packd prunes only inside each state's own folder).
"""
import gzip, hashlib, json, os, subprocess, sys, tarfile, time

SRC = "/custom_files/valhalla_tiles.tar"
CONF = "/custom_files/valhalla.json"
MARGIN = 0.5  # degrees, about 35 miles
# State boxes (minLat, minLon, maxLat, maxLon) from Postgres's `states` outlines. Alaska's runs past 180°; its roads
# don't, so it stops at -129.9.
BOXES = {
    "AK": (51.2156, -179.1467, 71.3878, -129.9), "AL": (30.2233, -88.4732, 35.0080, -84.8891),
    "AR": (33.0043, -94.6179, 36.4996, -89.6410), "AZ": (31.3322, -114.8165, 37.0043, -109.0452),
    "CA": (32.5344, -124.4096, 42.0095, -114.1312), "CO": (36.9924, -109.0603, 41.0034, -102.0415),
    "CT": (40.9801, -73.7278, 42.0506, -71.7870), "DC": (38.7916, -77.1198, 38.9951, -76.9094),
    "DE": (38.4512, -75.7887, 39.8390, -75.0489), "FL": (24.5213, -87.6349, 31.0009, -80.0314),
    "GA": (30.3579, -85.6052, 35.0012, -80.8404), "HI": (18.9104, -178.3347, 28.4021, -154.8068),
    "IA": (40.3757, -96.6386, 43.5012, -90.1401), "ID": (41.9882, -117.2430, 49.0009, -111.0436),
    "IL": (36.9703, -91.5131, 42.5085, -87.4952), "IN": (37.7717, -88.0979, 41.7606, -84.7846),
    "KS": (36.9930, -102.0517, 40.0032, -94.5884), "KY": (36.4971, -89.5715, 39.1475, -81.9650),
    "LA": (28.9286, -94.0431, 33.0195, -88.8170), "MA": (41.2380, -73.5081, 42.8866, -69.9284),
    "MD": (37.9117, -79.4877, 39.7230, -75.0489), "ME": (42.9778, -71.0839, 47.4597, -66.9499),
    "MI": (41.6961, -90.4181, 48.2388, -82.4135), "MN": (43.4994, -97.2392, 49.3844, -89.4940),
    "MO": (35.9957, -95.7747, 40.6136, -89.0988), "MS": (30.1754, -91.6550, 34.9961, -88.0979),
    "MT": (44.3580, -116.0492, 49.0014, -104.0396), "NC": (33.8423, -84.3219, 36.5881, -75.4606),
    "ND": (45.9351, -104.0489, 49.0006, -96.5545), "NE": (40.0000, -104.0535, 43.0017, -95.3083),
    "NH": (42.6970, -72.5572, 45.3055, -70.6106), "NJ": (38.9285, -75.5595, 41.3574, -73.8936),
    "NM": (31.3323, -109.0502, 37.0002, -103.0020), "NV": (35.0019, -120.0065, 42.0022, -114.0396),
    "NY": (40.4961, -79.7622, 45.0159, -71.8565), "OH": (38.4032, -84.8202, 41.9772, -80.5187),
    "OK": (33.6158, -103.0026, 37.0022, -94.4307), "OR": (41.9918, -124.5662, 46.2908, -116.4635),
    "PA": (39.7198, -80.5199, 42.2699, -74.6895), "RI": (41.1463, -71.8628, 42.0188, -71.1206),
    "SC": (32.0376, -83.3539, 35.2154, -78.5473), "SD": (42.4796, -104.0579, 45.9455, -96.4366),
    "TN": (34.9830, -90.3105, 36.6781, -81.6469), "TX": (25.8374, -106.6456, 36.5007, -93.5083),
    "UT": (36.9980, -114.0530, 42.0017, -109.0411), "VA": (36.5407, -83.6754, 39.4660, -75.2425),
    "VT": (42.7269, -73.4377, 45.0167, -71.4646), "WA": (45.5435, -124.7631, 49.0025, -116.9160),
    "WI": (42.4920, -92.8881, 47.0806, -86.8054), "WV": (37.2015, -82.6447, 40.6388, -77.7195),
    "WY": (40.9947, -111.0546, 45.0058, -104.0522),
}


def main():
    out, states = sys.argv[1], [s.upper() for s in sys.argv[2:]]
    os.makedirs(out, exist_ok=True)
    for st in states:
        t0 = time.time()
        a, b, c, d = BOXES[st]
        bbox = f"{b - MARGIN},{a - MARGIN},{d + MARGIN},{c + MARGIN}"  # minx,miny,maxx,maxy
        part = os.path.join(out, f".{st}.tar")
        # Reads the whole-US extract (mjolnir.tile_extract in the config) and keeps the tiles touching the box.
        subprocess.check_call(
            ["valhalla_build_extract", "-c", CONF, "-e", part, "-b", bbox, "--overwrite"], stdout=subprocess.DEVNULL)
        tar = os.path.join(out, f"{st}.tar")
        os.replace(part, tar)
        with tarfile.open(tar) as t:
            tiles = sum(1 for m in t if m.name.endswith(".gph"))
        gz = tar + ".gz"
        th, gh = hashlib.sha256(), hashlib.sha256()
        with open(tar, "rb") as f, open(gz + ".part", "wb") as raw:
            with gzip.GzipFile(fileobj=raw, mode="wb", compresslevel=6, mtime=0) as z:
                for chunk in iter(lambda: f.read(1 << 20), b""):
                    th.update(chunk)
                    z.write(chunk)
        os.replace(gz + ".part", gz)
        with open(gz, "rb") as f:
            for chunk in iter(lambda: f.read(1 << 20), b""):
                gh.update(chunk)
        info = {
            "file": f"roads/{st}.tar.gz", "bytes": os.path.getsize(gz), "sha256": gh.hexdigest(),
            "tarBytes": os.path.getsize(tar), "tarSha256": th.hexdigest(), "tiles": tiles, "bbox": bbox,
            "valhalla": "3.9.1", "sourceDate": time.strftime("%Y-%m-%d", time.gmtime(os.path.getmtime(SRC))),
            "builtAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        }
        os.remove(tar)
        index_path = os.path.join(out, "index.json")
        index = json.load(open(index_path)) if os.path.exists(index_path) else {}
        index[st] = info
        json.dump(index, open(index_path + ".part", "w"), indent=2, sort_keys=True)
        os.replace(index_path + ".part", index_path)
        print(f"{st}: {tiles} tiles, {info['tarBytes'] / 1e6:.1f} MB, {info['bytes'] / 1e6:.1f} MB gzipped, in {time.time() - t0:.0f} s", flush=True)


if __name__ == "__main__":
    main()
