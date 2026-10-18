// The services behind the Windows app: Docker (Postgres + PostGIS and the Valhalla routing
// server), the database schema, the routing road map, and the potHole server itself.
// Everything lives in the app's data folder (%APPDATA%\potHole), under its own Docker project
// ("pothole-app") and ports, so it never touches a potHole stack started from the source folder.
const { execFile, spawn } = require("node:child_process");
const crypto = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");
const https = require("node:https");
const path = require("node:path");

const PROJECT = "pothole-app";
const DOCKER_DESKTOP = [
  path.join(process.env.ProgramFiles || "C:\\Program Files", "Docker", "Docker", "Docker Desktop.exe"),
  path.join(process.env.LOCALAPPDATA || "", "Programs", "Docker", "Docker", "Docker Desktop.exe"),
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function run(cmd, args, opts = {}) {
  return new Promise((resolve, reject) => {
    execFile(cmd, args, { windowsHide: true, timeout: opts.timeout ?? 120000, ...opts }, (err, stdout, stderr) => {
      if (err) reject(new Error((stderr || stdout || err.message).toString().trim()));
      else resolve(stdout.toString().trim());
    });
  });
}

/** Settings kept in config.json: ports, the database password, the phone access key, the road map. */
function loadConfig(dataDir) {
  const file = path.join(dataDir, "config.json");
  let cfg = {};
  try {
    cfg = JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    cfg = {};
  }
  const defaults = {
    serverPort: 38170,
    lanPort: 38171,
    dbPort: 38172,
    routingPort: 38173,
    dbPassword: crypto.randomBytes(18).toString("base64url"),
    accessKey: crypto.randomBytes(12).toString("base64url"),
    routingRegion: "oklahoma",
    stopServicesOnQuit: true,
  };
  const merged = { ...defaults, ...cfg };
  fs.mkdirSync(dataDir, { recursive: true });
  fs.writeFileSync(file, JSON.stringify(merged, null, 2));
  return merged;
}

function saveConfig(dataDir, cfg) {
  fs.writeFileSync(path.join(dataDir, "config.json"), JSON.stringify(cfg, null, 2));
}

async function dockerRunning() {
  try {
    await run("docker", ["version", "--format", "{{.Server.Version}}"], { timeout: 20000 });
    return true;
  } catch {
    return false;
  }
}

/** Makes sure Docker is up: starts Docker Desktop if it's installed but not running. */
async function ensureDocker(status) {
  if (await dockerRunning()) return;
  try {
    await run("docker", ["--version"], { timeout: 15000 });
  } catch {
    const err = new Error("Docker Desktop isn't installed. potHole keeps its database and routing server in Docker.");
    err.code = "NO_DOCKER";
    throw err;
  }
  const exe = DOCKER_DESKTOP.find((p) => fs.existsSync(p));
  if (exe) {
    status("Starting Docker Desktop…");
    spawn(exe, [], { detached: true, stdio: "ignore", windowsHide: false }).unref();
  } else {
    status("Waiting for Docker to start…");
  }
  for (let i = 0; i < 90; i++) {
    await sleep(3000);
    if (await dockerRunning()) return;
    if (i % 5 === 4) status(`Waiting for Docker to start… (${(i + 1) * 3} s)`);
  }
  const err = new Error("Docker didn't start within 4.5 minutes. Start Docker Desktop, then press Retry.");
  err.code = "DOCKER_TIMEOUT";
  throw err;
}

function composeFile(dataDir, cfg) {
  const routingDir = path.join(dataDir, "routing").replace(/\\/g, "/");
  const yml = `# Written by the potHole app. Changes are overwritten when the app starts.
name: ${PROJECT}
services:
  db:
    image: postgis/postgis:16-3.4
    environment:
      POSTGRES_USER: pothole
      POSTGRES_PASSWORD: "${cfg.dbPassword}"
      POSTGRES_DB: pothole
    ports:
      - "127.0.0.1:${cfg.dbPort}:5432"
    volumes:
      - pgdata:/var/lib/postgresql/data
  valhalla:
    image: ghcr.io/valhalla/valhalla-scripted:3.9.1
    ports:
      - "127.0.0.1:${cfg.routingPort}:8002"
    volumes:
      - "${routingDir}:/custom_files"
volumes:
  pgdata:
`;
  const dir = path.join(dataDir, "docker");
  fs.mkdirSync(dir, { recursive: true });
  fs.mkdirSync(path.join(dataDir, "routing"), { recursive: true });
  const file = path.join(dir, "docker-compose.yml");
  fs.writeFileSync(file, yml);
  return file;
}

async function compose(file, args, timeout = 600000) {
  return run("docker", ["compose", "-f", file, ...args], { timeout });
}

/** Waits until Postgres answers, then brings the schema up to date. */
async function migrate(pg, databaseUrl, schemaFile, status) {
  let last;
  for (let i = 0; i < 60; i++) {
    const client = new pg.Client({ connectionString: databaseUrl });
    try {
      await client.connect();
      status("Updating the database…");
      await client.query(fs.readFileSync(schemaFile, "utf8"));
      await client.end();
      return;
    } catch (e) {
      last = e;
      await client.end().catch(() => undefined);
      await sleep(2000);
    }
  }
  throw new Error(`The database didn't start: ${last && last.message}`);
}

function download(url, dest, onProgress) {
  return new Promise((resolve, reject) => {
    const get = (u, redirects) => {
      https.get(u, { headers: { "user-agent": "potHole desktop" } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location && redirects < 5) {
          res.resume();
          get(new URL(res.headers.location, u).toString(), redirects + 1);
          return;
        }
        if (res.statusCode !== 200) {
          res.resume();
          reject(new Error(`${res.statusCode} downloading ${u}`));
          return;
        }
        const total = Number(res.headers["content-length"] || 0);
        let got = 0;
        const tmp = `${dest}.part`;
        const out = fs.createWriteStream(tmp);
        res.on("data", (c) => {
          got += c.length;
          onProgress(got, total);
        });
        res.pipe(out);
        out.on("finish", () => out.close(() => {
          fs.renameSync(tmp, dest);
          resolve();
        }));
        out.on("error", reject);
      }).on("error", reject);
    };
    get(url, 0);
  });
}

/** The road map Valhalla builds its routes from: one US state's OpenStreetMap extract from Geofabrik. */
async function ensureRoadMap(dataDir, region, status) {
  const dir = path.join(dataDir, "routing");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${region}-latest.osm.pbf`);
  if (fs.existsSync(file)) return false;
  // Another state's map: remove it and the routes built from it.
  for (const f of fs.readdirSync(dir)) {
    if (f.endsWith(".osm.pbf") || f === "valhalla_tiles" || f.startsWith("valhalla_tiles") || f === "file_hashes.txt") {
      fs.rmSync(path.join(dir, f), { recursive: true, force: true });
    }
  }
  const url = `https://download.geofabrik.de/north-america/us/${region}-latest.osm.pbf`;
  let lastShown = 0;
  await download(url, file, (got, total) => {
    if (Date.now() - lastShown < 500) return;
    lastShown = Date.now();
    const mb = (n) => (n / 1048576).toFixed(0);
    status(`Downloading the ${region} road map for drive times: ${mb(got)}${total ? ` of ${mb(total)}` : ""} MB`);
  });
  return true;
}

function waitForHttp(url, timeoutMs) {
  const until = Date.now() + timeoutMs;
  return new Promise((resolve, reject) => {
    const tryOnce = () => {
      const req = http.get(url, (res) => {
        res.resume();
        if (res.statusCode && res.statusCode < 500) resolve();
        else retry();
      });
      req.on("error", retry);
      req.setTimeout(3000, () => req.destroy());
    };
    const retry = () => {
      if (Date.now() > until) reject(new Error(`No answer from ${url}`));
      else setTimeout(tryOnce, 500);
    };
    tryOnce();
  });
}

module.exports = {
  PROJECT, loadConfig, saveConfig, ensureDocker, composeFile, compose, migrate, ensureRoadMap, waitForHttp, run,
};
