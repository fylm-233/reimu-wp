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
const report={checks:[]};async function until(e){const end=Date.now()+45000;while(Date.now()<end){if(await evaluate(e))return;await wait(120);}throw Error('Timeout '+e);}
try{
 await click('.sidebar nav .nav-item:nth-child(2)');await click('.cloud-tabs button:nth-child(2)');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");
 await evaluate("window.coverMorphs=0;window.rowEnters=0;const original=Element.prototype.animate;Element.prototype.animate=function(...args){if(this.classList.contains('playlist-cover-flight'))window.coverMorphs++;if(this.classList.contains('cloud-track'))window.rowEnters++;return original.apply(this,args)}");
 await click('.cloud-playlists .album-card');await until("Number(document.querySelector('.virtual-tracks')?.dataset.count)>40");await wait(600);
 assert(await evaluate("!!document.querySelector('.playlist-destination')"));assert.equal(await evaluate('window.coverMorphs'),1);
 assert.equal(await evaluate("[...document.querySelectorAll('.cloud-pagination button')].filter(b=>['上一页','下一页'].includes(b.textContent)).length"),0);
 report.checks.push('Cover morph reaches playlist header once; long playlist has no page controls');
 await evaluate("(()=>{const w=document.querySelector('.workspace'),r=document.querySelector('.virtual-tracks');w.scrollTop+=r.getBoundingClientRect().top-w.getBoundingClientRect().top})()");await wait(500);
 report.initial=await evaluate("({dom:document.querySelectorAll('.cloud-track').length,count:Number(document.querySelector('.virtual-tracks').dataset.count),entries:window.rowEnters})");assert(report.initial.dom<=40);assert(report.initial.entries>0);
 await evaluate("const root=document.querySelector('.workspace');root.scrollTop=root.scrollHeight;root.dispatchEvent(new Event('scroll'))");await wait(900);
 report.end=await evaluate("({dom:document.querySelectorAll('.cloud-track').length,first:Number(document.querySelector('.cloud-track').dataset.row),entries:window.rowEnters,scroll:document.querySelector('.workspace').scrollTop})");assert(report.end.first>0);assert(report.end.dom<=40);assert(report.end.entries>report.initial.entries);await capture('playlist-continuous-desktop');
 report.checks.push('Scrolling reaches later tracks, animates newly visible rows and keeps at most 40 DOM rows');
 for(const width of [420,320]){await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(500);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));assert.equal(await evaluate("document.querySelector('.cloud-track').getBoundingClientRect().height"),116);await capture('playlist-continuous-'+width);}
 await cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});const before=await evaluate('window.rowEnters');await evaluate("document.querySelector('.workspace').scrollTop=0");await wait(600);assert.equal(await evaluate('window.rowEnters'),before);
 report.checks.push('Mobile row geometry and reduced-motion preference verified');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('playlist-motion-failure');}
finally{await fs.writeFile(path.join(out,'playlist-motion-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');await cdp('Emulation.setEmulatedMedia',{features:[]});ws.close();}
