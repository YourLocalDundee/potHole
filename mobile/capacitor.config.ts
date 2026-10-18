import type { CapacitorConfig } from "@capacitor/cli";

const config: CapacitorConfig = {
  appId: "com.pothole.app",
  appName: "potHole",
  webDir: "dist",
  server: {
    // The page is http://localhost (a secure origin, so location and the database's storage work).
    // The app's own server answers its API calls; menus, maps and drive times come over https.
    androidScheme: "http",
  },
  android: {
    allowMixedContent: false,
  },
};

export default config;
