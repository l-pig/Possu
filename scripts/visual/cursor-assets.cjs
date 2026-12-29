// Offline compiler for the L-Pig Stitch source. Never execute the downloaded JS.
const fs = require('node:fs');
const {chromium} = require('playwright-core');
const {PNG} = require('pngjs/lib/png.js');

// Windows truncates c * alpha / 255 when loading PNG cursors. Encode the
// smallest channel value that restores Chromium's rounded premultiplied value.
function windowsPng(bytes) {
  const image = PNG.sync.read(bytes);
  const {data} = image;
  for (let p = 0; p < data.length; p += 4) {
    const a = data[p+3];
    if (!a || a === 255) continue;
    for (let i = p; i < p + 3; i++) {
      const target = Math.round(data[i] * a / 255);
      data[i] = Math.ceil(target * 255 / a);
    }
  }
  return PNG.sync.write(image);
}

const source = fs.readFileSync('design/reference/cursor-101/stitch.html', 'utf8');
const shadow = source.match(/\.sim-cursor\s*\{[^}]*filter:\s*([^;]+)/)[1];
const all = [...source.matchAll(/id: "possu-([\w-]+)",\s*category:[^]+?hotspot: \[(\d+), (\d+)\],[^]+?svg: `(<svg[^]+?<\/svg>)`/g)];
const ids = ['aim','ear-arrow','trotter-move','tail-resize-nwse','tail-resize-nesw',
  'tail-resize-ns','tail-resize-ew','forbidden','shape','arrow','text','pen','mosaic','stamp','eyedropper','highlighter','eraser','ruler','scroll'];
const items = ids.map(id => all.find(row => row[1] === id));
async function main() {
  const browser = await chromium.launch({executablePath: process.env.CHROMIUM});
  try {
    const data = [];
    for (const scale of [1,1.25,1.5,1.75,2,2.5,3,4]) {
      const page = await browser.newPage({viewport:{width:192,height:240}, deviceScaleFactor:scale, javaScriptEnabled:false});
      await page.route('**/*', route => route.abort());
      await page.setContent('<style>body{margin:0;display:grid;grid-template-columns:repeat(4,48px)}div{padding:8px}svg{display:block;filter:'+shadow+'}</style>'+
        items.map(row => '<div>'+row[4]+'</div>').join(''));
      if (process.argv.includes('--proof') && [1,2].includes(scale))
        await page.screenshot({path:'design/reference/cursor-101/svg-'+scale+'.png'});
      for (const [i,[,,x,y]] of items.entries()) {
        const png = windowsPng(await page.screenshot({omitBackground:true, clip:{x:i%4*48,y:Math.floor(i/4)*48,width:48,height:48}}));
        const header = Buffer.alloc(8);
        header.writeUInt32LE(png.length+4);
        header.writeUInt16LE(Math.round((8+Number(x))*scale),4);
        header.writeUInt16LE(Math.round((8+Number(y))*scale),6);
        data.push(header,png);
      }
      await page.close();
    }
    fs.writeFileSync('assets/capture-cursors.bin',Buffer.concat(data));
  } finally { await browser.close(); }
}
main().catch(error=>{console.error(error); process.exitCode=1;});
