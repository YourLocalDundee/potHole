import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  cacheComponents: true,
  partialPrefetching: true,
  // A self-contained server in .next/standalone, which the Windows app ships and runs.
  output: "standalone",
  // Loaded at run time by the database code and the state-outline setup; kept out of the bundle.
  serverExternalPackages: ["pg", "shapefile"],
};

export default nextConfig;
