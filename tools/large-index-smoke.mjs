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
 const until=Date.now()+30000;while(Date.now()<until){if(await evaluate("document.querySelector('.section-line span')?.textContent.includes('5000')"))break;await wait(100);}
 assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),40);
 report.checks.push('5000 cached records render 40 rows while source directory is absent');
 const end=Date.now()+15000;while(Date.now()<end){if(await evaluate("document.querySelector('.scan-status')?.textContent.includes('离线')"))break;await wait(200);}
 assert(await evaluate("document.querySelector('.scan-status')?.textContent.includes('已保留缓存曲库')"));
 assert(await evaluate("document.querySelector('.section-line span').textContent.includes('5000')"));
 assert(await evaluate("document.querySelector('.track-info small').textContent.includes('设备离线')"));
 await evaluate("document.querySelector('.workspace').scrollTop=3500");await wait(500);assert(await evaluate("Number(document.querySelector('.track-row').dataset.row)>0"));
 await input('.search-box input','Cached Song 4999');assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),1);
 report.checks.push('Offline refresh preserves all 5000 songs; continuous scrolling and search still work');
 await capture('large-index-offline');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));}
finally{await fs.writeFile(path.join(out,'large-index-report.json'),JSON.stringify(report,null,2));ws.close();}
