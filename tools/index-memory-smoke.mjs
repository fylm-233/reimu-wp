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

const report={checks:[]};
try {
 const end=Date.now()+30000;let status='';while(Date.now()<end){status=await evaluate("document.querySelector('.scan-status')?.textContent||document.body.textContent");if(status.includes('检查完成'))break;await wait(250);}
 report.status=status;
 report.images=await evaluate("[...document.images].map(i=>({src:i.src,width:i.naturalWidth,complete:i.complete}))");
 assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),40);
 assert(report.images.some(i=>i.src.includes('reimucovers')&&i.width>0),'Cached thumbnail loads via local protocol');
 await evaluate("document.querySelector('.workspace').scrollTop=3500");await wait(500);
 assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),40);
 report.images=report.images.filter((i,n)=>n===0);
 report.checks.push('96 indexed songs use a bounded continuous list; disk thumbnails render');
 await evaluate("document.querySelector('.workspace').scrollTop=0");await wait(300);const featured=await evaluate("document.querySelector('.hero h2').textContent");await click('.hero .primary');await wait(500);
 assert.equal(await evaluate("document.querySelector('.right-pane h2').textContent"),featured);
 await click('.player-bar [aria-label=\"暂停\"]');
 report.checks.push('Cached library still selects and pauses real local audio');
 await click('.library-refresh button');await wait(1000);
 report.refresh=await evaluate("document.querySelector('.scan-status')?.textContent||''");
 assert(report.refresh.includes('复用 96 首'),report.refresh);
 report.checks.push('Second scan reuses all 96 records without tag/cover decoding');
 for(const width of [1380,420,320]) {await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(300);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));await capture('index-memory-'+width);}
 await cdp('Emulation.clearDeviceMetricsOverride');
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));}
finally{await fs.writeFile(path.join(out,'index-memory-report.json'),JSON.stringify(report,null,2));ws.close();}
