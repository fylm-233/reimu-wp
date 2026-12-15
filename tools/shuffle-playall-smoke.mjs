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
const report={checks:[]};async function until(e,timeout=60000){const end=Date.now()+timeout;while(Date.now()<end){if(await evaluate(e))return;await wait(150);}throw Error('Timeout '+e);}
try{
 await until("!!document.querySelector('.sidebar')");await click('.sidebar nav .nav-item:nth-child(2)');await click('.cloud-tabs button:nth-child(2)');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");await click('.cloud-playlists .album-card');await until("document.querySelectorAll('.cloud-track').length>0");
 assert.equal(await evaluate("document.querySelectorAll('.playlist-play-actions button').length"),2);
 const first=await evaluate("document.querySelector('.cloud-song strong').textContent");await click('.playlist-play-actions .primary');await until("!!document.querySelector('.player-bar [aria-label=\"暂停\"]')");assert.equal(await evaluate("document.querySelector('.mini-track strong').textContent"),first);assert(await evaluate("!!document.querySelector('.player-bar [aria-label=\"顺序播放\"]')"));await click('.player-bar [aria-label="暂停"]');
 report.checks.push('Play-all starts the first playlist song through real online playback, in ordered mode');
 await click('.playlist-play-actions .toggle');await until("!!document.querySelector('.player-bar [aria-label=\"随机播放\"]')");await until("!!document.querySelector('.player-bar [aria-label=\"暂停\"]')");await click('.player-bar [aria-label="暂停"]');
 report.checks.push('Shuffle-all starts real online playback and selects shuffle mode with crossed-arrow icon');
 const modes=[];for(let i=0;i<4;i++){modes.push(await evaluate("document.querySelector('.player-bar .repeat').getAttribute('aria-label')"));await click('.player-bar .repeat');}assert.deepEqual(new Set(modes),new Set(['随机播放','顺序播放','列表循环','单曲循环']));
 for(const width of [1380,768,420,320]){await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(350);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));assert(await evaluate("[...document.querySelectorAll('.playlist-play-actions button')].every(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.right<=innerWidth})"));await capture('shuffle-playall-'+width);}
 report.checks.push('Four distinct modes cycle correctly; header actions fit desktop/tablet/phone widths');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('shuffle-playall-failure');}
finally{await fs.writeFile(path.join(out,'shuffle-playall-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
