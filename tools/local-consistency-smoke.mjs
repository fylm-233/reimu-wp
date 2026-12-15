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
const report={checks:[]};async function until(e){const end=Date.now()+20000;while(Date.now()<end){if(await evaluate(e))return;await wait(120);}throw Error('Timeout '+e);}
try{
 await until("document.querySelectorAll('.track-row').length>0");await wait(500);assert.equal(await evaluate("document.querySelectorAll('.track-row').length"),40);assert.equal(await evaluate("document.querySelectorAll('.library-body .pagination').length"),0);
 await evaluate("const w=document.querySelector('.workspace'),r=document.querySelector('.local-virtual');w.scrollTop=w.scrollTop+r.getBoundingClientRect().top-w.getBoundingClientRect().top+3500");await wait(600);
 assert(await evaluate("Number(document.querySelector('.track-row').dataset.row)>20"));assert.equal(await evaluate("getComputedStyle(document.querySelector('.local-virtual')).overflowY"),'visible');
 await evaluate("document.querySelector('.workspace').scrollTop=0");await click('.local-list-actions .primary');await until("!!document.querySelector('.player-bar [aria-label=\"暂停\"]')");await click('.player-bar [aria-label="暂停"]');await click('.local-list-actions .toggle');await until("!!document.querySelector('.player-bar [aria-label=\"随机播放\"]')");await until("!!document.querySelector('.player-bar [aria-label=\"暂停\"]')");await click('.player-bar [aria-label="暂停"]');
 report.checks.push('Local all-music has play-all/shuffle-all with real audio; single scroll renders 40 rows and reaches later tracks without pagination');
 await input('.search-box input','track-095');assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),1);await click('.local-list-actions .primary');await until("!!document.querySelector('.player-bar [aria-label=\"暂停\"]')");await click('.player-bar [aria-label="暂停"]');await click('.sidebar nav .nav-item:nth-child(4)');assert.equal(await evaluate("document.querySelectorAll('.workspace .track-row').length"),1);
 report.checks.push('Play-all respects filtered local scope; queue contains only that result');
 await click('.sidebar nav .nav-item:first-child');for(const width of [1380,420,320]){await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(300);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));assert.equal(await evaluate("document.querySelector('.track-row').getBoundingClientRect().height"),width<=560?64:60);await capture('local-consistency-'+width);}
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('local-consistency-failure');}
finally{await fs.writeFile(path.join(out,'local-consistency-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
