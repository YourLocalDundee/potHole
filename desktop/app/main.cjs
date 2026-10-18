// potHole for Windows. Starts Docker's database and routing server, brings the database up to
// date, runs the potHole server on this computer, opens it in a window, and lets a phone's browser
// on the same Wi-Fi use it through the LAN gateway (with an access key).
const { app, BrowserWindow, Menu, dialog, ipcMain, shell, utilityProcess } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const pg = require("pg");
const QRCode = require("qrcode");
const svc = require("./services.cjs");
const { lanAddresses, startLanProxy } = require("./lan-proxy.cjs");

app.setAppUserModelId("com.pothole.desktop");
if (!app.requestSingleInstanceLock()) app.quit();

const DATA = app.getPath("userData");
const LOGS = path.join(DATA, "logs");
// Packaged: the server and schema sit in resources/. Unpacked (npm run desktop): desktop/dist.
const RES = app.isPackaged ? process.resourcesPath : path.join(__dirname, "..", "dist");
const SERVER_DIR = path.join(RES, "server");
const SCHEMA = path.join(RES, "db", "schema.sql");
const README = path.join(RES, "README.md");

const STATE_SLUGS = [
  "alabama", "alaska", "arizona", "arkansas", "california", "colorado", "connecticut", "delaware",
  "district-of-columbia", "florida", "georgia", "hawaii", "idaho", "illinois", "indiana", "iowa", "kansas",
  "kentucky", "louisiana", "maine", "maryland", "massachusetts", "michigan", "minnesota", "mississippi",
  "missouri", "montana", "nebraska", "nevada", "new-hampshire", "new-jersey", "new-mexico", "new-york",
  "north-carolina", "north-dakota", "ohio", "oklahoma", "oregon", "pennsylvania", "rhode-island",
  "south-carolina", "south-dakota", "tennessee", "texas", "utah", "vermont", "virginia", "washington",
  "west-virginia", "wisconsin", "wyoming",
];

let cfg;
let win = null;
let server = null;
let lan = null;
let composePath = null;
let quitting = false;
let starting = false;

fs.mkdirSync(LOGS, { recursive: true });
const appLog = fs.createWriteStream(path.join(LOGS, "app.log"), { flags: "a" });
function log(line) {
  appLog.write(`${new Date().toISOString()} ${line}\n`);
}

const base = () => `http://127.0.0.1:${cfg.serverPort}`;

function status(text, extra = {}) {
  // Download progress only updates the screen.
  if (!extra.progress) log(text);
  if (win && !win.isDestroyed()) win.webContents.send("status", { text, ...extra });
}

function startServer() {
  const out = fs.createWriteStream(path.join(LOGS, "server.log"), { flags: "a" });
  server = utilityProcess.fork(path.join(SERVER_DIR, "server.js"), [], {
    cwd: SERVER_DIR,
    serviceName: "potHole server",
    stdio: "pipe",
    env: {
      ...process.env,
      NODE_ENV: "production",
      NEXT_TELEMETRY_DISABLED: "1",
      PORT: String(cfg.serverPort),
      HOSTNAME: "127.0.0.1",
      DATABASE_URL: `postgres://pothole:${encodeURIComponent(cfg.dbPassword)}@127.0.0.1:${cfg.dbPort}/pothole`,
      VALHALLA_URL: `http://127.0.0.1:${cfg.routingPort}`,
      CACHE_DIR: path.join(DATA, "cache"),
    },
  });
  server.stdout?.pipe(out);
  server.stderr?.pipe(out);
  server.on("exit", (code) => {
    log(`server exited with code ${code}`);
    server = null;
    if (!quitting && !starting) {
      status("The potHole server stopped. Press Retry to start it again.", { error: true });
      if (win && !win.isDestroyed()) win.loadFile(path.join(__dirname, "loading.html"));
    }
  });
}

function startLan() {
  if (lan) return;
  try {
    lan = startLanProxy({
      port: cfg.lanPort, targetHost: "127.0.0.1", targetPort: cfg.serverPort, key: cfg.accessKey, log,
    });
    lan.on("error", (e) => {
      log(`LAN gateway: ${e.message}`);
      lan = null;
    });
  } catch (e) {
    log(`LAN gateway failed: ${e.message}`);
  }
}

async function start() {
  if (starting) return;
  starting = true;
  try {
    status("Checking Docker…");
    await svc.ensureDocker(status);
    composePath = svc.composeFile(DATA, cfg);
    status("Starting the database (the first time, this downloads it: a few minutes)…");
    await svc.compose(composePath, ["up", "-d", "db"]);
    await svc.migrate(pg, `postgres://pothole:${encodeURIComponent(cfg.dbPassword)}@127.0.0.1:${cfg.dbPort}/pothole`, SCHEMA, status);
    // Drive times and routes. The first start downloads the state's road map and builds routes
    // from it in the background; searches work meanwhile.
    try {
      const fresh = await svc.ensureRoadMap(DATA, cfg.routingRegion, (t) => status(t, { progress: true }));
      status(fresh ? "Starting the routing server (it builds its road map now, about 10 minutes)…" : "Starting the routing server…");
      await svc.compose(composePath, ["up", "-d", "valhalla"]);
    } catch (e) {
      log(`routing: ${e.message}`);
      status(`Drive times won't work for now: ${e.message}`);
    }
    status("Starting potHole…");
    if (!server) startServer();
    await svc.waitForHttp(`${base()}/api/health`, 90000);
    startLan();
    status("Ready");
    await win.loadURL(base());
  } catch (e) {
    log(`start failed: ${e.stack || e.message}`);
    status(e.message, { error: true, code: e.code });
  } finally {
    starting = false;
  }
}

async function changeRoadMap(region) {
  if (region === cfg.routingRegion) return;
  const answer = await dialog.showMessageBox(win, {
    type: "question", buttons: ["Download it", "Cancel"], defaultId: 0, cancelId: 1,
    message: `Use the ${region.replace(/-/g, " ")} road map for drive times?`,
    detail: "potHole downloads it from Geofabrik (OpenStreetMap) and builds routes from it, which takes 5–30 minutes depending on the state. Drive times and trips don't work until that's done.",
  });
  if (answer.response !== 0) return;
  cfg.routingRegion = region;
  svc.saveConfig(DATA, cfg);
  try {
    await svc.compose(composePath, ["rm", "-sf", "valhalla"]);
    await svc.ensureRoadMap(DATA, region, (t) => { log(t); win?.setTitle(`potHole — ${t}`); });
    await svc.compose(composePath, ["up", "-d", "valhalla"]);
    win?.setTitle("potHole");
    dialog.showMessageBox(win, { message: "The new road map is downloaded. The routing server is building routes from it now." });
  } catch (e) {
    win?.setTitle("potHole");
    dialog.showErrorBox("Road map", e.message);
  }
}

function menu() {
  return Menu.buildFromTemplate([
    {
      label: "potHole",
      submenu: [
        { label: "Search", click: () => win?.loadURL(base()) },
        { label: "Phone setup…", click: () => win?.loadURL(`${base()}/?view=settings`) },
        { label: "Data and refreshes", click: () => win?.loadURL(`${base()}/?view=data`) },
        { type: "separator" },
        {
          label: "Road map for drive times",
          submenu: STATE_SLUGS.map((s) => ({
            label: s.replace(/-/g, " ").replace(/\b\w/g, (c) => c.toUpperCase()),
            type: "radio",
            checked: cfg.routingRegion === s,
            click: () => changeRoadMap(s),
          })),
        },
        {
          label: "Stop Docker services when quitting",
          type: "checkbox",
          checked: cfg.stopServicesOnQuit,
          click: (m) => { cfg.stopServicesOnQuit = m.checked; svc.saveConfig(DATA, cfg); },
        },
        { label: "Open data folder", click: () => shell.openPath(DATA) },
        { label: "Open logs", click: () => shell.openPath(LOGS) },
        { type: "separator" },
        { role: "quit" },
      ],
    },
    { role: "editMenu" },
    { role: "viewMenu" },
    {
      label: "Help",
      submenu: [
        { label: "Read me", click: () => (fs.existsSync(README) ? shell.openPath(README) : undefined) },
        {
          label: "About potHole",
          click: () => dialog.showMessageBox(win, {
            title: "About potHole", message: `potHole ${app.getVersion()}`,
            detail: `Compares dispensary menu prices inside an area you pick on a map.\n\nData folder: ${DATA}`,
          }),
        },
      ],
    },
  ]);
}

function createWindow() {
  win = new BrowserWindow({
    width: 1440, height: 920, minWidth: 900, minHeight: 600, title: "potHole",
    icon: path.join(__dirname, "icon.png"),
    webPreferences: { preload: path.join(__dirname, "preload.cjs"), contextIsolation: true, sandbox: true },
  });
  // Links to stores, menus and maps open in the normal browser.
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/.test(url)) shell.openExternal(url);
    return { action: "deny" };
  });
  win.webContents.on("will-navigate", (e, url) => {
    if (url.startsWith(base()) || url.startsWith("file:")) return;
    e.preventDefault();
    if (/^https?:/.test(url)) shell.openExternal(url);
  });
  win.loadFile(path.join(__dirname, "loading.html"));
  win.webContents.once("did-finish-load", () => start());
}

const fromApp = (e) => {
  try {
    return new URL(e.senderFrame.url).origin === new URL(base()).origin || e.senderFrame.url.startsWith("file:");
  } catch {
    return false;
  }
};

ipcMain.handle("phone-info", async (e) => {
  if (!fromApp(e)) return null;
  const all = lanAddresses();
  const ip = all[0];
  if (!ip || !lan) return null;
  const url = `http://${ip}:${cfg.lanPort}`;
  return {
    url, key: cfg.accessKey, otherUrls: all.slice(1).map((a) => `http://${a}:${cfg.lanPort}`),
    qr: await QRCode.toDataURL(`${url}/?key=${encodeURIComponent(cfg.accessKey)}`, { margin: 1, width: 240 }),
  };
});
ipcMain.handle("retry", (e) => { if (fromApp(e)) start(); });
ipcMain.handle("open-logs", (e) => { if (fromApp(e)) shell.openPath(LOGS); });
ipcMain.handle("get-docker", (e) => { if (fromApp(e)) shell.openExternal("https://www.docker.com/products/docker-desktop/"); });

app.on("second-instance", () => {
  if (!win) return;
  if (win.isMinimized()) win.restore();
  win.focus();
});

app.whenReady().then(() => {
  cfg = svc.loadConfig(DATA);
  log(`starting potHole ${app.getVersion()} (data in ${DATA})`);
  Menu.setApplicationMenu(menu());
  createWindow();
});

app.on("window-all-closed", () => app.quit());

app.on("before-quit", (e) => {
  if (quitting) return;
  quitting = true;
  e.preventDefault();
  (async () => {
    try {
      server?.kill();
      lan?.close();
      if (cfg?.stopServicesOnQuit && composePath) await svc.compose(composePath, ["stop"], 60000);
    } catch (err) {
      log(`stopping services: ${err.message}`);
    } finally {
      app.exit(0);
    }
  })();
});
