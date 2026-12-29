// Compile the approved SVG into the launcher bitmap, CPUI tray bytes and Windows icon.
// Run from the workspace root with playwright-core and Chromium available.
const fs = require('node:fs');
const { chromium } = require('playwright-core');
const sizes = [16, 24, 32, 48, 64, 128, 256];

async function main() {
  const svg = fs.readFileSync('assets/possu.svg', 'utf8');
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  try {
    const page = await browser.newPage();
    await page.route('**/*', route => route.abort());
    // Inline rendering preserves Stitch's gradient rounding and antialiasing.
    await page.setContent('<style>body{margin:0}</style>' + svg);
    async function render(size) {
      await page.setViewportSize({ width: size, height: size });
      return page.screenshot({ omitBackground: true, type: 'png' });
    }
    if (process.argv[2]) fs.writeFileSync(process.argv[2], await render(1024));
    const entries = [];
    for (const size of sizes) {
      const data = await render(size);
      if (size === 32) {
        const pixels = await page.evaluate(async png => {
          const logo = new Image();
          logo.src = 'data:image/png;base64,' + png;
          await logo.decode();
          const canvas = document.createElement('canvas');
          const ctx = canvas.getContext('2d');
          ctx.drawImage(logo, 0, 0);
          return Array.from(ctx.getImageData(0, 0, 32, 32).data);
        }, data.toString('base64'));
        fs.writeFileSync('assets/tray.rgba', Buffer.from(pixels));
      }
      entries.push({ size, data });
    }
    const index = Buffer.alloc(6 + 16 * entries.length);
    index.writeUInt16LE(1, 2);
    index.writeUInt16LE(entries.length, 4);
    let offset = index.length;
    const images = entries.map(({ size, data }, i) => {
      const p = 6 + i * 16;
      index[p] = index[p + 1] = size % 256;
      index.writeUInt16LE(1, p + 4);
      index.writeUInt16LE(32, p + 6);
      index.writeUInt32LE(data.length, p + 8);
      index.writeUInt32LE(offset, p + 12);
      offset += data.length;
      if (size === 256) fs.writeFileSync('assets/possu.png', data);
      return data;
    });
    fs.writeFileSync('assets/possu.ico', Buffer.concat([index, ...images]));
  } finally {
    await browser.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
