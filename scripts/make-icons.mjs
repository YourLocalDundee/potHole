// Draws the potHole icon (a white map pin on a green rounded square) and writes the icon files
// for the Windows app, the web page and the Android app. No image libraries: shapes are drawn
// with distance tests and 4x4 supersampling, and PNG/ICO files are written by hand.
//
//   node scripts/make-icons.mjs            # Windows + web icons
//   node scripts/make-icons.mjs --android  # also the Android launcher icons (after `cap add android`)
import { mkdirSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { deflateSync } from "node:zlib";

const GREEN = [47, 125, 79];
const DARK = [31, 77, 51];
const WHITE = [255, 255, 255];

/** Coverage (0..1) of each layer at a point in the unit square. */
function shapes(x, y, { background, inset }) {
  // Inset shrinks the pin for adaptive icons (Android crops the outer third).
  const s = (v, c = 0.5) => c + (v - c) / inset;
  const px = s(x), py = s(y);
  const r = 0.2;
  const insideBg = background
    ? (() => {
        const rad = 0.22, cx = Math.min(Math.max(x, rad), 1 - rad), cy = Math.min(Math.max(y, rad), 1 - rad);
        return (x - cx) ** 2 + (y - cy) ** 2 <= rad * rad;
      })()
    : false;
  // Pin: a circle plus the triangle from its tangent points down to the tip.
  const cx = 0.5, cy = 0.4, tipY = 0.84;
  const inCircle = (px - cx) ** 2 + (py - cy) ** 2 <= r * r;
  const d = tipY - cy;
  const t = Math.asin(r / d); // half-angle of the cone at the tip
  const dy = tipY - py;
  const inCone = py >= cy && py <= tipY && Math.abs(px - cx) <= dy * Math.tan(t) + 1e-9 && dy >= 0;
  const inPin = inCircle || (inCone && py >= cy + r * Math.sin(t) - 0.001);
  const inHole = (px - cx) ** 2 + (py - cy) ** 2 <= (r * 0.45) ** 2;
  return { insideBg, inPin: inPin && !inHole, inHole: inHole };
}

function render(size, opts) {
  const px = Buffer.alloc(size * size * 4);
  const N = 4;
  for (let j = 0; j < size; j++) {
    for (let i = 0; i < size; i++) {
      let bg = 0, pin = 0, hole = 0, shade = 0;
      for (let a = 0; a < N; a++) {
        for (let b = 0; b < N; b++) {
          const x = (i + (a + 0.5) / N) / size, y = (j + (b + 0.5) / N) / size;
          const s = shapes(x, y, opts);
          if (s.inPin) pin++;
          else if (s.inHole && opts.background) hole++;
          else if (s.inHole) hole++;
          else if (s.insideBg) {
            bg++;
            if (y > 0.55) shade++;
          }
        }
      }
      const total = N * N;
      const k = (j * size + i) * 4;
      // Mix: white pin over the green (slightly darker at the bottom) background.
      const bgCol = GREEN.map((c, n) => c + ((DARK[n] - c) * shade) / Math.max(1, bg + hole) * 0.35);
      const holeCol = opts.background ? bgCol : GREEN;
      const r = (pin * WHITE[0] + bg * bgCol[0] + hole * holeCol[0]);
      const g = (pin * WHITE[1] + bg * bgCol[1] + hole * holeCol[1]);
      const bl = (pin * WHITE[2] + bg * bgCol[2] + hole * holeCol[2]);
      const cover = pin + bg + hole;
      px[k] = cover ? Math.round(r / cover) : 0;
      px[k + 1] = cover ? Math.round(g / cover) : 0;
      px[k + 2] = cover ? Math.round(bl / cover) : 0;
      px[k + 3] = Math.round((255 * cover) / total);
    }
  }
  return px;
}

const CRC = new Int32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c;
});
function crc32(buf) {
  let c = -1;
  for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ -1) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}
function png(size, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    rgba.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0)),
  ]);
}
function ico(sizes) {
  const pngs = sizes.map((s) => png(s, render(s, { background: true, inset: 1 })));
  const head = Buffer.alloc(6 + 16 * pngs.length);
  head.writeUInt16LE(0, 0);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pngs.length, 4);
  let offset = head.length;
  pngs.forEach((p, n) => {
    const e = 6 + 16 * n;
    head[e] = sizes[n] >= 256 ? 0 : sizes[n];
    head[e + 1] = sizes[n] >= 256 ? 0 : sizes[n];
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(p.length, e + 8);
    head.writeUInt32LE(offset, e + 12);
    offset += p.length;
  });
  return Buffer.concat([head, ...pngs]);
}
const write = (path, data) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
  console.log(`wrote ${path}`);
};

write("desktop/build/icon.ico", ico([16, 24, 32, 48, 64, 128, 256]));
write("desktop/build/icon.png", png(512, render(512, { background: true, inset: 1 })));
write("src/app/favicon.ico", ico([16, 32, 48]));
write("src/app/icon.png", png(192, render(192, { background: true, inset: 1 })));
write("src/app/apple-icon.png", png(180, render(180, { background: true, inset: 1 })));

if (process.argv.includes("--android")) {
  const res = "mobile/android/app/src/main/res";
  if (!existsSync(res)) throw new Error("Run `npx cap add android` in mobile/ first");
  const dens = { mdpi: 1, hdpi: 1.5, xhdpi: 2, xxhdpi: 3, xxxhdpi: 4 };
  for (const [d, f] of Object.entries(dens)) {
    const legacy = Math.round(48 * f), fg = Math.round(108 * f);
    write(join(res, `mipmap-${d}`, "ic_launcher.png"), png(legacy, render(legacy, { background: true, inset: 1 })));
    write(join(res, `mipmap-${d}`, "ic_launcher_round.png"), png(legacy, render(legacy, { background: true, inset: 1 })));
    // Adaptive icon foreground: the pin alone, inside the middle 2/3 that every launcher shows.
    write(join(res, `mipmap-${d}`, "ic_launcher_foreground.png"), png(fg, render(fg, { background: false, inset: 0.62 })));
  }
}
