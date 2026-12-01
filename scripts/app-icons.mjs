// Draws every app icon in src-tauri/icons from the logo in assets/:
//
//   npm i --no-save playwright
//   node scripts/app-icons.mjs
//
// assets/app-icon.svg is the full-size icon. assets/app-icon-small.svg is the
// same mark drawn larger on its tile, used for 48 px and below (taskbar, title
// bar, Start menu list, small desktop icons), where the full-size padding
// would leave the mark only a few pixels tall.
//
// icon.ico holds every size Windows asks for at 100-200% scaling, so Windows
// never shrinks the 256 px picture itself. Each entry is a PNG.

import { readFileSync, writeFileSync } from "node:fs";
import { chromium } from "playwright";

const OUT = "src-tauri/icons";
const FULL = readFileSync("assets/app-icon.svg", "utf8");
const SMALL = readFileSync("assets/app-icon-small.svg", "utf8");
const SMALL_UP_TO = 48;

const ICO_SIZES = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];

// Tauri's PNGs and the Windows Store tiles.
const PNGS = {
  "32x32.png": 32,
  "64x64.png": 64,
  "128x128.png": 128,
  "128x128@2x.png": 256,
  "icon.png": 512,
  "Square30x30Logo.png": 30,
  "Square44x44Logo.png": 44,
  "Square71x71Logo.png": 71,
  "Square89x89Logo.png": 89,
  "Square107x107Logo.png": 107,
  "Square142x142Logo.png": 142,
  "Square150x150Logo.png": 150,
  "Square284x284Logo.png": 284,
  "Square310x310Logo.png": 310,
  "StoreLogo.png": 50,
};

// The macOS bundle icon: each type code and its pixel size.
const ICNS = [["icp4", 16], ["icp5", 32], ["icp6", 64], ["ic07", 128], ["ic08", 256], ["ic09", 512], ["ic10", 1024]];

const browser = await chromium.launch();
const page = await browser.newPage({ deviceScaleFactor: 1 });
const cache = new Map();

async function render(size) {
  if (cache.has(size)) return cache.get(size);
  const svg = size <= SMALL_UP_TO ? SMALL : FULL;
  await page.setViewportSize({ width: size, height: size });
  await page.setContent(
    `<html><body style="margin:0;background:transparent">` +
      `<img src="data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}" width="${size}" height="${size}" style="display:block">` +
      `</body></html>`,
  );
  await page.locator("img").evaluate((img) => img.decode());
  const png = await page.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: size, height: size } });
  cache.set(size, png);
  return png;
}

for (const [name, size] of Object.entries(PNGS)) writeFileSync(`${OUT}/${name}`, await render(size));

// ICO: a 6-byte header, a 16-byte entry per picture, then the PNGs.
const pictures = [];
for (const size of ICO_SIZES) pictures.push([size, await render(size)]);
const head = Buffer.alloc(6 + 16 * pictures.length);
head.writeUInt16LE(0, 0);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(pictures.length, 4);
let offset = head.length;
pictures.forEach(([size, png], i) => {
  const at = 6 + 16 * i;
  head.writeUInt8(size >= 256 ? 0 : size, at);
  head.writeUInt8(size >= 256 ? 0 : size, at + 1);
  head.writeUInt8(0, at + 2);
  head.writeUInt8(0, at + 3);
  head.writeUInt16LE(1, at + 4);
  head.writeUInt16LE(32, at + 6);
  head.writeUInt32LE(png.length, at + 8);
  head.writeUInt32LE(offset, at + 12);
  offset += png.length;
});
writeFileSync(`${OUT}/icon.ico`, Buffer.concat([head, ...pictures.map(([, png]) => png)]));

// ICNS: "icns" and the total length, then type, length and PNG for each size.
const parts = [];
for (const [type, size] of ICNS) {
  const png = await render(size);
  const part = Buffer.alloc(8);
  part.write(type, 0, "ascii");
  part.writeUInt32BE(png.length + 8, 4);
  parts.push(part, png);
}
const body = Buffer.concat(parts);
const icnsHead = Buffer.alloc(8);
icnsHead.write("icns", 0, "ascii");
icnsHead.writeUInt32BE(body.length + 8, 4);
writeFileSync(`${OUT}/icon.icns`, Buffer.concat([icnsHead, body]));

await browser.close();
console.log(`Wrote ${Object.keys(PNGS).length} PNGs, icon.ico (${ICO_SIZES.length} sizes) and icon.icns to ${OUT}.`);
