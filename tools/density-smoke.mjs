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
const report={checks:[],layouts:[]};async function until(e){const end=Date.now()+35000;while(Date.now()<end){if(await evaluate(e))return;await wait(120);}throw Error('Timeout '+e);}
try{
 await until("!!document.querySelector('.sidebar')");await click('.sidebar nav .nav-item:nth-child(2)');await click('.cloud-tabs button:nth-child(2)');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");await click('.cloud-playlists .album-card');await until("document.querySelectorAll('.cloud-track').length>0");await wait(500);
 for(const width of [1380,1024,768,420,320]){
  await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(450);
  const m=await evaluate("(()=>{const row=document.querySelector('.cloud-track'),bar=document.querySelector('.player-bar'),r=bar.getBoundingClientRect();return {width:innerWidth,scrollWidth:document.documentElement.scrollWidth,rowHeight:row.getBoundingClientRect().height,clippedRows:[...document.querySelectorAll('.cloud-track')].filter(e=>e.scrollHeight>e.clientHeight+1).length,barHeight:r.height,barBottom:r.bottom,controls:[...document.querySelectorAll('.player-bar .transport button')].filter(e=>e.getBoundingClientRect().width>0).length,overflow:getComputedStyle(document.querySelector('.virtual-tracks')).overflowY}})()");
  assert(m.scrollWidth<=width+1);assert.equal(m.rowHeight,width<=560?116:84);assert.equal(m.clippedRows,0);assert.equal(m.controls,5);assert.equal(m.overflow,'visible');assert(m.barBottom<=901);report.layouts.push(m);await capture('density-playlist-'+width);
 }
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});await click('.sidebar nav .nav-item:first-child');await click('.library-sources button:first-child');await capture('density-local-desktop');await click('.sidebar-bottom .nav-item');await capture('density-settings-desktop');
 report.checks.push('Song row geometry, uncut text/actions, all five player controls and single-scroll layout checked at five widths');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('density-failure');}
finally{await fs.writeFile(path.join(out,'density-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
