// Browser-level integration test against this app's opt-in local WebView inspector.
// Run the desktop app with --inspect, then: node tools/ui-smoke.mjs
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, 'outputs');
await fs.mkdir(out, { recursive: true });
let targets=[];
for(let attempt=0;attempt<30;attempt++) {
 try { targets=await (await fetch('http://127.0.0.1:9237/json/list')).json(); if(targets.some(t=>t.url==='http://dioxus.index.html/'))break; } catch {}
 await new Promise(r=>setTimeout(r,500));
}
const target = targets.find(t => t.url === 'http://dioxus.index.html/');
assert(target, 'Reimu WebView target must exist');
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
let seq = 0;
const pending = new Map();
ws.onmessage = e => {
  const msg = JSON.parse(e.data);
  if (!msg.id) return;
  const callbacks = pending.get(msg.id);
  if (!callbacks) return;
  pending.delete(msg.id);
  if (msg.error) callbacks.reject(Error(JSON.stringify(msg.error)));
  else callbacks.resolve(msg.result);
};
function cdp(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = ++seq;
    const timer = setTimeout(() => { pending.delete(id); reject(Error(`CDP timeout: ${method}`)); }, 15000);
    pending.set(id, { resolve: x => { clearTimeout(timer); resolve(x); }, reject: e => { clearTimeout(timer); reject(e); } });
    ws.send(JSON.stringify({ id, method, params }));
  });
}
async function evaluate(expression) {
  const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  if (r.exceptionDetails) throw Error(JSON.stringify(r.exceptionDetails));
  return r.result.value;
}
const wait = ms => new Promise(r => setTimeout(r, ms));
async function click(selector) {
  const found = await evaluate(`(()=>{const e=document.querySelector(${JSON.stringify(selector)});if(!e)return false;e.click();return true})()`);
  assert(found, `Missing ${selector}`);
  await wait(450);
}
async function input(selector, value) {
  await evaluate(`(()=>{const e=document.querySelector(${JSON.stringify(selector)}); e.value=${JSON.stringify(value)};e.dispatchEvent(new Event('input',{bubbles:true}))})()`);
  await wait(450);
}
async function capture(name) {
  const r = await cdp('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  await fs.writeFile(path.join(out, `${name}.png`), Buffer.from(r.data, 'base64'));
}
const baseline=process.argv.includes('--baseline');
const report={mode:baseline?'baseline':'fixed',checks:[]};
async function until(expression,timeout=40000){const end=Date.now()+timeout;while(Date.now()<end){if(await evaluate(expression))return;await wait(100);}throw Error('Timeout: '+expression);}
try{
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await click('.sidebar nav .nav-item:first-child');
 await wait(900);
 await evaluate(`(()=>{window.qaMotion=[];window.qaEmpty=0;window.qaTrack=false;window.qaCardStarts=new Map();if(window.qaCardHandler)document.removeEventListener('animationstart',window.qaCardHandler,true);window.qaCardHandler=e=>{if(e.animationName==='cloud-card-turnstile')window.qaCardStarts.set(e.target,(window.qaCardStarts.get(e.target)||0)+1)};document.addEventListener('animationstart',window.qaCardHandler,true);const orig=window.qaOriginalAnimate||Element.prototype.animate;window.qaOriginalAnimate=orig;Element.prototype.animate=function(...args){const a=orig.apply(this,args);window.qaMotion.push({className:this.className,tag:this.tagName,text:this.textContent?.slice(0,20),at:performance.now()});return a};new MutationObserver(()=>{if(window.qaTrack&&document.querySelectorAll('.cloud-playlists .album-card').length===0)window.qaEmpty++}).observe(document.body,{subtree:true,childList:true});})()`);
 await click('.sidebar nav .nav-item:nth-child(2)');
 await until(`document.querySelectorAll('.cloud-playlists .album-card').length>0&&!document.querySelector('.cloud-results[aria-busy="true"]')`);
 await wait(1000);
 report.firstHeadingStarts=await evaluate(`window.qaMotion.filter(e=>e.tag==='H1').length`);
 await evaluate(`window.qaMotion=[];window.qaEmpty=0;window.qaTrack=true;window.qaCards=[...document.querySelectorAll('.cloud-playlists .album-card')]`);
 await click('.cloud-tabs button:first-child');
 await until(`document.querySelectorAll('.cloud-playlists .album-card').length>0&&!document.querySelector('.cloud-results[aria-busy="true"]')`);
 await wait(900);
 report.repeat=await evaluate(`({emptyMutations:window.qaEmpty,headingStarts:window.qaMotion.filter(e=>e.tag==='H1').length,sameNodes:window.qaCards.every((e,i)=>e===document.querySelectorAll('.cloud-playlists .album-card')[i]),count:document.querySelectorAll('.cloud-playlists .album-card').length,imageURLs:[...document.querySelectorAll('.cloud-playlists img')].slice(0,3).map(e=>e.src)})`);
 if(!baseline){assert.equal(report.repeat.emptyMutations,0);assert.equal(report.repeat.headingStarts,0);assert(report.repeat.sameNodes);assert.equal(report.firstHeadingStarts,1);assert(report.repeat.imageURLs.every(s=>s.includes('param=')));report.checks.push('Loaded recommendations remain mounted and do not replay the page timeline');}
 if(!baseline){
  report.cardAnimationStarts=await evaluate(`Math.max(0,...window.qaCardStarts.values())`);
  assert.equal(report.cardAnimationStarts,1);
  await evaluate(`window.qaMotion=[];window.qaTrack=false`);
  await click('.cloud-tabs button:nth-child(2)');
  await until(`document.querySelector('.cloud-content .section-line h2').textContent==='排行榜'&&!document.querySelector('.cloud-results[aria-busy="true"]')&&document.querySelectorAll('.cloud-playlists .album-card').length>0`);
  await click('.cloud-tabs button:first-child');
  await until(`document.querySelector('.cloud-content .section-line h2').textContent==='推荐歌单'&&!document.querySelector('.cloud-results[aria-busy="true"]')`);
  await wait(900);
  report.categoryHeadingStarts=await evaluate(`window.qaMotion.filter(e=>e.tag==='H1').length`);
  assert.equal(report.categoryHeadingStarts,0);
  report.checks.push('Cards animate once on mount, category updates never restart the page heading');
  await cdp('Emulation.setDeviceMetricsOverride',{width:360,height:900,deviceScaleFactor:1,mobile:false});await wait(350);
  assert(await evaluate(`document.querySelector('.workspace').scrollWidth<=document.querySelector('.workspace').clientWidth+1`));
  await capture('discovery-stable-mobile');
  report.checks.push('Recommendation layout remains within the mobile viewport');
  await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});await wait(350);
 }
 await capture(baseline?'discovery-before':'discovery-after');
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);console.error(report);process.exitCode=1;await capture('discovery-stability-failure');}
finally{await fs.writeFile(path.join(out,baseline?'discovery-baseline.json':'discovery-stability-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
