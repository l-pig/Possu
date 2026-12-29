// Replay the same synthetic pen sequence as native::tests::stitch_brushes.
// The original interactive Stitch demo runs offline in an isolated browser page.
const {chromium}=require('playwright-core');
const fs=require('node:fs');
async function main() {
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM});
  try {
    for(const name of ['marker','pen']){
      const page=await browser.newPage({viewport:{width:1280,height:1024}});
      await page.route('**/*',route=>route.abort());
      await page.setContent(fs.readFileSync('design/reference/strokes-83/'+name+'.html','utf8'));
      await page.waitForTimeout(2500);
      const output=await page.evaluate(name=>{
        document.getElementById('clearBtn').click();
        const stage=document.getElementById('canvasStage');
        stage.setPointerCapture=()=>{};
        for(let j=0;j<=75;j++){
          const t=j/75;
          const e=new PointerEvent(j?'pointermove':'pointerdown',{pointerType:'pen',pressure:Math.max(0.08,Math.sin(t*Math.PI))});
          Object.defineProperties(e,{offsetX:{value:20+j*(name==='marker'?3:5)},offsetY:{value:48+(name==='marker'?0:Math.trunc(26*Math.sin(t*13)))}});
          stage.dispatchEvent(e);
        }
        stage.dispatchEvent(new PointerEvent('pointerup',{pointerType:'pen'}));
        const canvas=document.createElement('canvas');
        canvas.width=name==='marker'?265:415; canvas.height=96;
        const ctx=canvas.getContext('2d');
        ctx.fillStyle='white';ctx.fillRect(0,0,canvas.width,canvas.height);
        ctx.drawImage(document.getElementById(name==='marker'?'highlightCanvas':'inkCanvas'),0,0);
        if(!ctx.getImageData(0,0,canvas.width,canvas.height).data.some(x=>x<220))throw Error('Empty demo');
        return canvas.toDataURL().split(',')[1];
      },name);
      fs.writeFileSync('design/reference/strokes-83/'+name+'.png',Buffer.from(output,'base64'),{flag:'wx'});
      await page.close();
    }
  } finally {await browser.close();}
}
main().catch(e=>{console.error(e);process.exitCode=1});
