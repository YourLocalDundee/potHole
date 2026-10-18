// Lets the phone app reach a potHole server started with `npm run dev` or `npm start`:
//
//   npm run lan                       # gateway on port 3001 to the server on port 3000
//   npm run lan -- --port 3001 --target 3000
//
// Uses POTHOLE_ACCESS_KEY from .env, or makes one up and prints it. Enter the address and key
// in the phone app (the desktop app shows them as a QR code instead).
import { lanAddresses, newKey, startLanProxy } from "../src/lan/proxy";

function arg(name: string, fallback: string): string {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 ? process.argv[i + 1] : fallback;
}

const port = Number(arg("port", "3001"));
const target = Number(arg("target", process.env.PORT ?? "3000"));
const key = process.env.POTHOLE_ACCESS_KEY || newKey();
if (!process.env.POTHOLE_ACCESS_KEY) {
  console.log(`No POTHOLE_ACCESS_KEY in .env, using a new one for this run. Add this line to .env to keep it:`);
  console.log(`POTHOLE_ACCESS_KEY=${key}\n`);
}
startLanProxy({ port, targetHost: "127.0.0.1", targetPort: target, key, log: console.log });
const ip = lanAddresses()[0] ?? "this-computer's-ip";
console.log(`Phone app server address: http://${ip}:${port}`);
console.log(`Access key:               ${key}`);
console.log(`Or in the phone's browser: http://${ip}:${port}/?key=${key}`);
