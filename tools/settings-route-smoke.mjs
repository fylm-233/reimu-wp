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
async function until(e,timeout=20000){const end=Date.now()+timeout;while(Date.now()<end){if(await evaluate(e))return;await wait(100);}throw Error('Timeout: '+e);}
async function mode(value){await evaluate(`(()=>{const s=document.querySelector('[aria-label="歌词显示模式"]');s.value='${value}';s.dispatchEvent(new Event('change',{bubbles:true}));})()`);await wait(300);}
try {
 await cdp('Emulation.setDeviceMetricsOverride',{width:1690,height:1100,deviceScaleFactor:1,mobile:false});await until("!!document.querySelector('.hero')");await wait(800);
 await evaluate("window.headerStarts=0;window.tabStarts=0;window.sourceNav=document.querySelector('.library-sources');const original=Element.prototype.animate;Element.prototype.animate=function(...args){if(this.matches('.page-heading>*'))window.headerStarts++;if(this.closest('[role=tablist]')||this.querySelector('[role=tablist]'))window.tabStarts++;return original.apply(this,args)}");
 await click('.library-sources button:nth-child(2)');await click('.library-sources button:nth-child(3)');await click('.library-sources button:first-child');await click('.pivot button:nth-child(2)');await click('.pivot button:first-child');
 assert.equal(await evaluate('window.headerStarts'),0);assert.equal(await evaluate('window.tabStarts'),0);assert(await evaluate('window.sourceNav===document.querySelector(".library-sources")'));report.checks.push('Secondary tab bars remain mounted and never receive entry animations');report.checks.push('Library source and pivot switches never replay the page title');
 await click('.sidebar-bottom .nav-item');assert.equal(await evaluate('window.headerStarts'),2);await mode(0);
 await click('.sidebar nav .nav-item:first-child');assert.equal(await evaluate('window.headerStarts'),2);
 await click('.hero .primary');await until("document.querySelectorAll('.inline-lyrics .lyric-line').length>10");
 assert.equal(await evaluate("document.querySelectorAll('.inline-lyrics .lyric-translation').length"),0);
 await click('.sidebar-bottom .nav-item');assert.equal(await evaluate('window.headerStarts'),2);await mode(1);await click('.sidebar nav .nav-item:first-child');
 const translated=await evaluate("(()=>{const span=document.querySelector('.inline-lyrics .lyric-translation');const buttons=[...document.querySelectorAll('.inline-lyrics .lyric-line')];return {index:buttons.indexOf(span.parentElement),text:span.textContent,count:document.querySelectorAll('.inline-lyrics .lyric-translation').length}})()");assert(translated.count>0);
 await click('.sidebar-bottom .nav-item');await mode(2);await click('.sidebar nav .nav-item:first-child');
 assert.equal(await evaluate(`document.querySelectorAll('.inline-lyrics .lyric-original')[${translated.index}].textContent`),translated.text);
 assert.equal(await evaluate("document.querySelectorAll('.inline-lyrics .lyric-translation').length"),0);
 report.checks.push('Original, bilingual and translation-only modes use real timestamp-aligned translations');
 await click('.sidebar-bottom .nav-item');await mode(1);await capture('settings-lyrics-modes');await click('.sidebar nav .nav-item:first-child');
 assert.equal(JSON.parse(await fs.readFile(path.join(root,'data/test-library-lyrics-live.settings.json'),'utf8')).lyric_mode,1);
 report.checks.push('Lyric display preference persists to isolated settings file; repeated primary-page visits keep title stable');
 await capture('settings-bilingual-desktop');await click('.player-bar [aria-label="暂停"]');
 await click('.sidebar nav .nav-item:nth-child(2)');assert.equal(await evaluate('window.headerStarts'),4);await click('.cloud-tabs button:nth-child(2)');assert.equal(await evaluate('window.headerStarts'),4);
 report.checks.push('New primary page animates heading once; its secondary tabs do not animate it');
 await cdp('Emulation.setDeviceMetricsOverride',{width:420,height:900,deviceScaleFactor:1,mobile:false});await click('.mini-track');await click('.now-overlay .cover-face');assert(await evaluate("document.querySelectorAll('.now-overlay .lyric-translation').length>0"));assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'));await capture('settings-bilingual-mobile');
 assert.equal(await evaluate('window.tabStarts'),0);report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('settings-route-failure');}
finally{await fs.writeFile(path.join(out,'settings-route-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
