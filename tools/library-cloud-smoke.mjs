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
const report={checks:[],layouts:[]};
async function settle(){for(let i=0;i<160;i++){if(await evaluate(`!document.querySelector('.cloud-results[aria-busy="true"]')`))return;await wait(250);}throw Error('Library request timed out');}
try {
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await click('.sidebar nav .nav-item:first-child');
 await click('.library-sources button:nth-child(2)');await settle();
 assert.equal(await evaluate(`document.querySelector('h1').textContent`),'音乐库');
 assert.equal(await evaluate(`document.querySelector('.library-sources .selected').textContent`),'我的云歌单');
 assert(await evaluate(`!!document.querySelector('.cloud-library-tools')`));
 report.playlistsMessage=await evaluate(`document.querySelector('.cloud-error')?.textContent||document.querySelector('.cloud-content .section-line h2').textContent`);
 await capture('library-cloud-playlists');
 report.checks.push('My cloud playlists embedded in music library, with account access');
 await click('.library-sources button:nth-child(3)');await settle();
 assert.equal(await evaluate(`document.querySelector('.library-sources .selected').textContent`),'我喜欢的音乐');
 report.likesMessage=await evaluate(`document.querySelector('.cloud-error')?.textContent||document.querySelector('.cloud-content .section-line h2').textContent`);
 report.checks.push('Cloud liked songs embedded in music library');
 for(const width of [1380,768,420,360]){
 await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(300);
 const m=await evaluate(`({width:innerWidth,scrollWidth:document.documentElement.scrollWidth,main:document.querySelector('.workspace').scrollWidth,client:document.querySelector('.workspace').clientWidth})`);
 assert(m.scrollWidth<=width+1);assert(m.main<=m.client+1);report.layouts.push(m);await capture('library-cloud-'+width);
 }
 await click('.library-sources button:first-child');
 assert.equal(await evaluate(`document.querySelectorAll('.track-table .track-row').length`),4);
 report.checks.push('Online cache stays out of local library');
 await click('.library-sources button:nth-child(2)'); await settle();
 await click('.cloud-library-tools .match-button');
 await click('.account-settings .primary');
 let qrReady=false;
 for(let i=0;i<120;i++){qrReady=await evaluate(`document.querySelector('.login-qr')?.naturalWidth>0`);if(qrReady)break;await wait(250);}
 assert(qrReady,'QR login image must render');
 report.checks.push('QR login API and locally rendered QR image');
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);console.error(report);process.exitCode=1;await capture('library-cloud-failure');}
finally {await fs.writeFile(path.join(out,'library-cloud-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
