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
const report={checks:[],samples:[]};
try{
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await wait(900);
 await click('.sidebar-bottom .nav-item');
 await evaluate(`document.querySelector('.sidebar nav .nav-item:first-child').click()`);
 await wait(65);
 report.samples=await evaluate(`(()=>{
 const nodes=[...document.querySelectorAll('.workspace [data-motion-duration]')];
 const animations=nodes.map(el=>({el,a:el.getAnimations().find(a=>a.id==='wp-turnstile')})).filter(x=>x.a);
 animations.forEach(({a})=>a.pause());
 const results=animations.map(({el,a})=>{
  const {duration,delay}=a.effect.getTiming();const samples=[];
  for(const fraction of [0,.1,.35,.7,1]){a.currentTime=delay+duration*fraction;const r=el.getBoundingClientRect();samples.push({fraction,x:r.x,y:r.y});}
  return {element:el.className||el.tagName,samples};
 });animations.forEach(({a})=>a.finish());return results;
 })()`);
 assert(report.samples.length>=4);
 for(const item of report.samples){const ys=item.samples.map(s=>s.y),xs=item.samples.map(s=>s.x);assert(Math.max(...ys)-Math.min(...ys)<1,'Vertical drift: '+item.element);assert(Math.max(...xs)-Math.min(...xs)<1,'Hinge drift: '+item.element);}
 report.checks.push('Local library items rotate around a stationary left hinge at five animation times');
 await capture('library-fixed-hinge');
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);console.error(report);process.exitCode=1;await capture('hinge-failure');}
finally{await fs.writeFile(path.join(out,'hinge-axis-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
