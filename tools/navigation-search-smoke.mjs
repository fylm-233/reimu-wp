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
async function until(e){const end=Date.now()+40000;while(Date.now()<end){if(await evaluate(e))return;await wait(150);}throw Error('Timeout '+e);}
try{
 await until("!!document.querySelector('.sidebar')");await click('.sidebar nav .nav-item:nth-child(2)');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");
 const first=await evaluate("document.querySelector('.cloud-playlists .album-card h3').textContent");await click('.cloud-playlists .album-card');await until("document.querySelectorAll('.cloud-track').length>0");
 const title=await evaluate("document.querySelector('.cloud-song strong').textContent");await input('.search-box input',title);
 assert.equal(await evaluate("document.querySelector('h1').textContent"),'发现');assert(await evaluate("[...document.querySelectorAll('.cloud-song strong')].every(e=>e.textContent.toLowerCase().includes(document.querySelector('.search-box input').value.toLowerCase()))"));
 await input('.search-box input','qa-no-such-track-938247');assert.equal(await evaluate("document.querySelectorAll('.cloud-track').length"),0);await click('[aria-label="清除搜索"]');await until("document.querySelectorAll('.cloud-track').length>0");
 report.checks.push('Playlist search filters current cloud tracks without leaving discovery; clearing restores tracks');
 await click('.cloud-track-links button:nth-last-child(2)');await until("document.querySelector('.cloud-content .section-line h2')?.textContent==='专辑曲目'");
 await click('.scope-navigation button');await until("document.querySelector('.cloud-content .section-line h2')?.textContent!=='专辑曲目'");assert(await evaluate("document.querySelectorAll('.cloud-track').length>0"));
 await click('.scope-navigation button');await until("document.querySelectorAll('.cloud-playlists .album-card').length>0");assert.equal(await evaluate("document.querySelector('.cloud-playlists .album-card h3').textContent"),first);
 report.checks.push('Nested album -> playlist -> recommended playlists returns through previous levels');
 await click('.sidebar nav .nav-item:first-child');await click('.library-sources button:first-child');await click('.pivot button:nth-child(2)');await click('.album-card');
 await input('.search-box input','qa-no-such-local-938');assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),0);assert(await evaluate("!!document.querySelector('.scope-navigation')"));await click('[aria-label="清除搜索"]');assert.equal(await evaluate("document.querySelectorAll('.track-table .track-row').length"),1);
 await click('.library-sources button:nth-child(3)');await input('.search-box input','QA filter');assert.equal(await evaluate("document.querySelector('.library-sources .selected').textContent"),'我喜欢的音乐');
 await click('.sidebar nav .nav-item:nth-child(4)');await input('.search-box input','no match');assert.equal(await evaluate("document.querySelector('h1').textContent"),'播放队列');assert.equal(await evaluate("document.querySelectorAll('.workspace .track-row').length"),0);
 report.checks.push('Search stays inside local album, cloud liked music and playback queue scopes');report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));}
finally{await fs.writeFile(path.join(out,'navigation-search-report.json'),JSON.stringify(report,null,2));ws.close();}
