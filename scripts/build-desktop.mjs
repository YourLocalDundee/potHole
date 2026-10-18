// Builds potHole for Windows: the production Next.js server, the desktop app around it, and the
// installer in release/.
//
//   npm run build:desktop              # everything, ends with release/potHole-Setup-<version>.exe
//   npm run build:desktop -- --no-next # reuse the last `next build`
//   npm run build:desktop -- --no-pack # stage only (then `npm run desktop` runs it unpacked)
import { execSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { build } from "esbuild";

const has = (f) => process.argv.includes(f);
const sh = (cmd, cwd = ".") => execSync(cmd, { stdio: "inherit", cwd, env: { ...process.env, NEXT_TELEMETRY_DISABLED: "1" } });

if (!has("--no-next")) sh("npx next build");
if (!existsSync(".next/standalone/server.js")) throw new Error("No .next/standalone: next.config.ts needs output: \"standalone\"");

// 1. The server, its static files, the schema and the read-me, in desktop/dist.
const dist = "desktop/dist";
rmSync(dist, { recursive: true, force: true });
cpSync(".next/standalone", join(dist, "server"), {
  recursive: true,
  dereference: true,
  // The source folder's .env holds that machine's database address; the app sets its own.
  filter: (src) => !/[\\/]\.env[^\\/]*$/.test(src),
});
cpSync(".next/static", join(dist, "server", ".next", "static"), { recursive: true });
if (existsSync("public")) cpSync("public", join(dist, "server", "public"), { recursive: true });
mkdirSync(join(dist, "db"), { recursive: true });
cpSync("db/schema.sql", join(dist, "db", "schema.sql"));
cpSync("README.md", join(dist, "README.md"));

// 2. The LAN gateway for phones, bundled into the app.
await build({
  entryPoints: ["src/lan/proxy.ts"],
  outfile: "desktop/app/lan-proxy.cjs",
  bundle: true,
  platform: "node",
  format: "cjs",
  target: "node20",
  banner: { js: "// Built from src/lan/proxy.ts by scripts/build-desktop.mjs. Don't edit." },
});
cpSync("desktop/build/icon.png", "desktop/app/icon.png");

// 3. The app's own packages (pg, qrcode).
const lock = "desktop/app/node_modules/.package-lock.json";
if (!existsSync(lock) || statSync(lock).mtimeMs < statSync("desktop/app/package.json").mtimeMs) {
  sh("npm install --omit=dev --no-audit --no-fund", "desktop/app");
}

// 4. The installer.
if (!has("--no-pack")) sh("npx electron-builder --win nsis --x64 --config electron-builder.yml --publish never");
console.log(has("--no-pack") ? "Staged in desktop/dist. Run it with: npm run desktop" : "Installer is in release/");
