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
const report={checks:[]};async function until(e){const end=Date.now()+40000;while(Date.now()<end){if(await evaluate(e))return;await wait(120);}throw Error('Timeout '+e);}
try{
 await until("!!document.querySelector('.sidebar')");await click('.sidebar nav .nav-item:nth-child(2)');await click('.cloud-tabs button:nth-child(2)');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");await click('.cloud-playlists .album-card');await until("Number(document.querySelector('.virtual-tracks')?.dataset.count)>40");await wait(600);
 assert.equal(await evaluate("getComputedStyle(document.querySelector('.virtual-tracks')).overflowY"),'visible');
 await evaluate("const w=document.querySelector('.workspace'),r=document.querySelector('.virtual-tracks');w.scrollTop=w.scrollTop+r.getBoundingClientRect().top-w.getBoundingClientRect().top+6000");await wait(900);
 report.scroll=await evaluate("({first:Number(document.querySelector('.cloud-track').dataset.row),rows:document.querySelectorAll('.cloud-track').length,innerScroll:document.querySelector('.virtual-tracks').scrollTop,outerScroll:document.querySelector('.workspace').scrollTop})");assert(report.scroll.first>20);assert(report.scroll.rows<=40);assert.equal(report.scroll.innerScroll,0);
 report.checks.push('Only workspace scrolls; later songs render through outer scrolling with bounded DOM');await capture('single-scroll-playlist');
 await evaluate("window.returnRows=0;window.returnHeadings=0;window.returnTabs=0;const a=Element.prototype.animate;Element.prototype.animate=function(...args){if(this.matches('.cloud-track'))window.returnRows++;if(this.matches('.page-heading>*'))window.returnHeadings++;if(this.closest('[role=tablist]'))window.returnTabs++;return a.apply(this,args)}");
 await click('.mini-track');await click('.overlay-close');await wait(300);assert(await evaluate('window.returnRows>0'));assert(Math.abs((await evaluate("document.querySelector('.workspace').scrollTop"))-report.scroll.outerScroll)<5);
 await evaluate("document.querySelector('.workspace').scrollTop=0;window.returnHeadings=0");await wait(250);await click('.mini-track');await click('.overlay-close');await wait(300);assert(await evaluate('window.returnHeadings>0'));assert.equal(await evaluate('window.returnTabs'),0);
 report.checks.push('Closing expanded player replays visible page and heading entry while keeping scroll and static tabs');
 for(const width of [420,320]){await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(350);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));assert.equal(await evaluate("getComputedStyle(document.querySelector('.virtual-tracks')).overflowY"),'visible');}
 await cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});await evaluate('window.returnHeadings=0');await click('.mini-track');await click('.overlay-close');assert.equal(await evaluate('window.returnHeadings'),0);
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('single-scroll-failure');}
finally{await fs.writeFile(path.join(out,'single-scroll-return-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');await cdp('Emulation.setEmulatedMedia',{features:[]});ws.close();}
