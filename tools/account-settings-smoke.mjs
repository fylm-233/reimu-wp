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
async function until(e){const end=Date.now()+25000;while(Date.now()<end){if(await evaluate(e))return;await wait(150);}throw Error('Timeout: '+e);}
try{
 await until("!!document.querySelector('.library-sources')");await click('.library-sources button:nth-child(2)');
 assert.equal(await evaluate("document.querySelectorAll('.workspace .login-qr,.library-account,.cloud-account').length"),0);
 await click('.cloud-library-tools .match-button');assert(await evaluate("!!document.querySelector('.account-settings')"));
 await click('.account-settings .primary');await until("!!document.querySelector('.settings-login-qr img')");
 report.checks.push('Cloud library contains no login panel or QR; settings link opens dedicated account settings and real QR');
 const qr=await evaluate("document.querySelector('.settings-login-qr img').src");
 await click('.sidebar nav .nav-item:first-child');assert.equal(await evaluate("document.querySelectorAll('.workspace .login-qr').length"),0);
 await click('.sidebar nav .nav-item:nth-child(2)');assert.equal(await evaluate("document.querySelectorAll('.workspace .login-qr,.cloud-account').length"),0);
 await click('.sidebar-bottom .nav-item');assert.equal(await evaluate("document.querySelector('.settings-login-qr img').src"),qr);
 assert(await evaluate("!!document.querySelector('.account-settings [aria-label=\"在线音质\"]')"));
 report.checks.push('Library/discovery remain compact during login; returning to settings retains active QR and quality controls');
 for(const width of [1380,420,320]){await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(250);assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));await capture('account-settings-'+width);}
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));}
finally{await fs.writeFile(path.join(out,'account-settings-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
