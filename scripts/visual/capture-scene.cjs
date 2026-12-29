// Render only the fictitious application beneath the capture overlay.
// Dependencies: playwright-core, @material-symbols/svg-400, @fontsource-variable/{inter,jetbrains-mono,noto-sans-sc}.
const fs = require('node:fs'), path = require('node:path');
const { chromium } = require('playwright-core');
const dir = path.resolve('target/capture-scene');
fs.mkdirSync(dir,{recursive:true});
const read = file => fs.readFileSync(file,'utf8');
const picker = process.argv.includes('--picker');
const src = read(picker ? 'design/prototypes/capture-picker.html' : 'design/prototypes/capture-edit.html');
function before(marker){
  const index=src.indexOf('<!-- '+marker);
  if(index<0)throw new Error('Stitch prototype changed: '+marker);
  return index;
}
// Keep application content and layout containers. No screenshot controls,
// annotation artwork, magnifier, scrim or reference image enters the scene.
let html = (src.slice(0,before('Scrim & Selection Border'))+
  src.slice(before('INSIDE THE SELECTION'),before('ANNOTATION 1:'))+
  src.slice(src.indexOf('\n',src.indexOf('<div ',before('ANNOTATION 1:'))),before('ANNOTATION 2:')))
  .replace(/<link [^>]+>/g,'')
  .replace(/<script src=.*?<\/script>/,'<script src="tailwind.js"></script>')
  .replace(/<div class="mosaic-block.*?<\/div>/,'<span class="text-label-sm">DEMO-123456-FAKE-KEY</span>');
fs.copyFileSync(process.argv[2],path.join(dir,'tailwind.js'));
let css='';
for (const [id,font] of [['inter','Inter'],['jetbrains-mono','JetBrains Mono'],['noto-sans-sc','Noto Sans SC']]){
  const file=require.resolve('@fontsource-variable/'+id+'/index.css');
  // Chinese fallback in the mock desktop uses regular and bold faces.
  let rules=read(file);
  if(id==='noto-sans-sc'){
    rules=rules.replaceAll('font-weight: 100 900;', 'font-weight: 400; font-variation-settings:"wght" 400;')+
      rules.replaceAll('font-weight: 100 900;', 'font-weight: 700; font-variation-settings:"wght" 700;');
  }
  css+=rules.replaceAll(font+' Variable',font).replaceAll('./files/',path.dirname(file)+'/files/');
}
html=html.replace('</head>', '<style>'+css+' body *:not(.material-symbols-outlined){font-family:Inter,"Noto Sans SC"} .font-label-sm{font-family:"JetBrains Mono","Noto Sans SC"!important}</style></head>');
html=html.replace(/<span class="material-symbols-outlined ([^"]+)">(\w+)<\/span>/g,(_,cls,id)=>{
 const svg=read(require.resolve('@material-symbols/svg-400/outlined/'+id+'.svg'));
 return '<span class="'+cls+'">'+svg.replace('width="48" height="48"','width="1em" height="1em" fill="currentColor"')+'</span>';
});
fs.writeFileSync(path.join(dir,'index.html'),html);
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.CHROMIUM});
 try{
 const page=await browser.newPage({viewport:{width:picker?1296:1280,height:1024},deviceScaleFactor:2});
 await page.route(/^https?:/,r=>r.abort());
 await page.goto('file://'+dir+'/index.html');
 if(picker) await page.addStyleTag({content:"body{width:1280px!important}"});
 await page.evaluate(()=>document.fonts.ready);
 await page.waitForSelector('h2');
 console.log(await page.locator('h2').boundingBox());
 await page.screenshot(picker ? {path:'target/capture-picker-scene.png',clip:{x:0,y:0,width:1296,height:1024},captureBeyondViewport:true} : {path:'target/capture-scene.png'});
 }finally{await browser.close()}
})();
