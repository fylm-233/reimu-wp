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
try{
 await wait(600);
 await click('.sidebar nav .nav-item:first-child');
 await evaluate("window.savedAnimate=Element.prototype.animate;window.barStarts=0;window.contentStarts=0;window.savedNav=document.querySelector('.library-sources');Element.prototype.animate=function(...args){if(this.closest('[role=tablist]')||this.querySelector('[role=tablist]'))window.barStarts++;else window.contentStarts++;return window.savedAnimate.apply(this,args)}");
 await click('.library-sources button:first-child');const pivot=await evaluate("!!document.querySelector('.pivot')");assert(pivot);
 await click('.pivot button:nth-child(2)');await click('.pivot button:first-child');await click('.library-sources button:nth-child(2)');await click('.library-sources button:nth-child(3)');
 const result=await evaluate("({barStarts:window.barStarts,contentStarts:window.contentStarts,sameNav:window.savedNav===document.querySelector('.library-sources')})");
 assert.equal(result.barStarts,0);assert(result.contentStarts>0);assert(result.sameNav);report.motion=result;
 report.checks.push('Delivered build keeps source/pivot tabs static while content animates; source DOM identity survives local/cloud switches');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));}
finally{await evaluate('if(window.savedAnimate)Element.prototype.animate=window.savedAnimate');await fs.writeFile(path.join(out,'static-tabs-report.json'),JSON.stringify(report,null,2));ws.close();}
