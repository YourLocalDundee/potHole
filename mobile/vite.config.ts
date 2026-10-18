// Bundles potHole into the Android app: the same screens (src/components) and the same server
// code (src/app/api, src/server, src/ingest) as the web app, so the phone works on its own. A few
// files are swapped for phone versions (mobile/src/server): the database (PGlite instead of a
// Postgres server), requests to other sites (Android's HTTP client), and Node-only bits.
//
// `vite build --mode web` (npm run build:web) builds the web page instead: only the screens, into dist-web,
// for the Bun server on minime (deploy/bun/server.ts), which answers the API itself.
import { fileURLToPath, URL } from "node:url";
import { resolve } from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const root = fileURLToPath(new URL("..", import.meta.url));
const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
const key = (p: string) => resolve(p).replace(/\\/g, "/").toLowerCase();

/** Project file -> its phone version. */
const swaps = new Map([
  ["src/lib/db.ts", "./src/server/db.ts"],
  ["src/lib/net.ts", "./src/server/net.ts"],
  ["src/ingest/http-cache.ts", "./src/server/http-cache.ts"],
].map(([from, to]) => [key(resolve(root, from)), here(to)]));
const modules: Record<string, string> = {
  "next/server": here("./src/server/next-server.ts"),
  "node:fs": here("./src/server/node-fs.ts"),
};

// Android's packaging unzips any .gz file in the app's assets and drops the extension, so the
// database extensions (postgis.tar.gz, pg_trgm.tar.gz) ship as .tgz, which it leaves alone.
const assetFileNames = (a: { names?: string[] }) =>
  a.names?.some((n) => n.endsWith(".tar.gz")) ? "assets/[name]-[hash].tgz" : "assets/[name]-[hash][extname]";

function phoneServer(): Plugin {
  return {
    name: "pothole-phone-server",
    enforce: "pre",
    async resolveId(source, importer, options) {
      if (modules[source]) return modules[source];
      // Relative and absolute paths only (the @/ alias has already made those absolute).
      if (!importer || !/^(\.|\/|[A-Za-z]:[\\/])/.test(source)) return null;
      const r = await this.resolve(source, importer, { ...options, skipSelf: true });
      return r ? swaps.get(key(r.id.split("?")[0])) ?? null : null;
    },
  };
}

export default defineConfig(({ mode }) => mode === "web" ? {
  plugins: [react()],
  resolve: {
    alias: [
      { find: /^@\/(.*)$/, replacement: `${root}src/$1` },
      { find: /^next\/dynamic$/, replacement: here("./src/next-dynamic.tsx") },
    ],
    dedupe: ["react", "react-dom", "maplibre-gl", "terra-draw", "terra-draw-maplibre-gl-adapter"],
  },
  // Icons and the Android app download (public/downloads) come along.
  publicDir: resolve(root, "public"),
  server: { fs: { allow: [root] } },
  build: {
    outDir: "dist-web", emptyOutDir: true, chunkSizeWarningLimit: 2500, target: "es2022",
    rollupOptions: { input: here("./web.html") },
  },
} : {
  plugins: [phoneServer(), react()],
  resolve: {
    alias: [
      { find: /^@\/(.*)$/, replacement: `${root}src/$1` },
      { find: /^next\/dynamic$/, replacement: here("./src/next-dynamic.tsx") },
    ],
    // One copy of React and the map libraries: the project's.
    dedupe: ["react", "react-dom", "maplibre-gl", "terra-draw", "terra-draw-maplibre-gl-adapter"],
  },
  server: { fs: { allow: [root] } },
  // The server code reads a few settings from process.env. Drive times come from the public Valhalla
  // server run by FOSSGIS e.V. (OpenStreetMap's own routing).
  define: {
    "process.env": JSON.stringify({ NODE_ENV: "production", VALHALLA_URL: "https://valhalla1.openstreetmap.de" }),
  },
  worker: { format: "es", rollupOptions: { output: { assetFileNames } } },
  optimizeDeps: { exclude: ["@electric-sql/pglite", "@electric-sql/pglite-postgis"] },
  build: {
    outDir: "dist", emptyOutDir: true, chunkSizeWarningLimit: 2500, target: "es2022",
    rollupOptions: { output: { assetFileNames } },
  },
});
