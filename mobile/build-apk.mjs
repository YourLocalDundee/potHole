// Builds the signed Android APK: release/potHole-<version>.apk
//
//   cd mobile && npm run apk
//
// Needs JDK 21 and the Android SDK (platform 36, build tools 36): set ANDROID_HOME, or it uses
// D:\Dev\Android\sdk. The first run makes a signing key (pothole-release.jks + keystore.properties,
// both kept out of git). Keep them: an update to the app must be signed with the same key.
import { execFileSync, execSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const sdk = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || "D:\\Dev\\Android\\sdk";
if (!existsSync(sdk)) throw new Error(`Android SDK not found at ${sdk}. Set ANDROID_HOME.`);
const env = { ...process.env, ANDROID_HOME: sdk, ANDROID_SDK_ROOT: sdk };
const run = (cmd, cwd = ".") => execSync(cmd, { stdio: "inherit", cwd, env });

run("npx vite build");
run("npx cap sync android");

// Where Gradle finds the SDK.
writeFileSync("android/local.properties", `sdk.dir=${sdk.replace(/\\/g, "\\\\").replace(/:/g, "\\:")}\n`);

// The signing key, made once.
if (!existsSync("keystore.properties")) {
  const pass = randomBytes(18).toString("base64url");
  execFileSync("keytool", [
    "-genkeypair", "-keystore", "pothole-release.jks", "-alias", "pothole", "-keyalg", "RSA", "-keysize", "2048",
    "-validity", "10000", "-storepass", pass, "-keypass", pass, "-dname", "CN=potHole, O=potHole, C=US",
  ], { stdio: "inherit" });
  writeFileSync("keystore.properties",
    `storeFile=pothole-release.jks\nstorePassword=${pass}\nkeyAlias=pothole\nkeyPassword=${pass}\n`);
  console.log("Made a signing key: mobile/pothole-release.jks (password in mobile/keystore.properties). Back them up.");
}

run(process.platform === "win32" ? ".\\gradlew.bat assembleRelease" : "./gradlew assembleRelease", "android");

const version = JSON.parse(readFileSync("package.json", "utf8")).version;
const apk = join("android", "app", "build", "outputs", "apk", "release", "app-release.apk");
mkdirSync(join("..", "release"), { recursive: true });
const out = join("..", "release", `potHole-${version}.apk`);
copyFileSync(apk, out);
// The website's download (Settings > Get the app), shipped with the server image.
mkdirSync(join("..", "public", "downloads"), { recursive: true });
copyFileSync(apk, join("..", "public", "downloads", "potHole.apk"));
console.log(`APK: ${out} (and public/downloads/potHole.apk)`);
