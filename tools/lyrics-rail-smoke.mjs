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

const mode=process.argv[2]||'live';const report={mode,checks:[]};
async function until(expression,timeout=40000){const end=Date.now()+timeout;while(Date.now()<end){if(await evaluate(expression))return;await wait(100);}throw Error('Timeout '+expression);}
try {
 await cdp('Emulation.setDeviceMetricsOverride',{width:1690,height:1100,deviceScaleFactor:1,mobile:false});
 await until("!!document.querySelector('.hero .primary')");
 assert.equal(await evaluate("document.querySelectorAll('.right-pane .transport,.right-pane .progress-control,.right-pane .artwork-flip').length"),0);
 await click('.hero .primary');
 await until("document.querySelectorAll('.right-pane .inline-lyrics .lyric-line').length>10");
 await until("document.querySelector('.right-pane .rail-art img')?.naturalWidth>0");
 report.lines=await evaluate("document.querySelectorAll('.right-pane .inline-lyrics .lyric-line').length");
 report.status=await evaluate("document.querySelector('.right-pane .lyric-status').textContent");
 if(mode==='cached')assert(report.status.includes('本机缓存'),report.status);else {await click('.right-pane .lyric-retry');await until("document.querySelector('.right-pane .lyric-status').textContent.includes('已缓存')");report.status=await evaluate("document.querySelector('.right-pane .lyric-status').textContent");}
 report.checks.push('Desktop rail has cover + inline synced lyrics, no duplicated progress or transport controls');
 if(mode!=='cached'){
 await click('.right-pane .inline-lyrics .lyric-line:nth-child(20)');await wait(500);
 assert(Number(await evaluate("document.querySelector('.player-bar .seek').value"))>30);
 await click('.player-bar [aria-label="暂停"]');await wait(700);
 const metrics=await evaluate("(()=>{const p=document.querySelector('.inline-lyric-scroll'),a=p.querySelector('.lyric-active');const r=p.getBoundingClientRect(),l=a.getBoundingClientRect();return {height:p.clientHeight,scroll:p.scrollTop,visible:l.bottom>r.top&&l.top<r.bottom}})()");
 assert(metrics.height>100);assert(metrics.visible);report.scroll=metrics;
 report.checks.push('Clicking a lyric seeks real local audio; active line scrolls inside the rail');
 await capture('lyrics-rail-desktop');
 await cdp('Emulation.setDeviceMetricsOverride',{width:420,height:900,deviceScaleFactor:1,mobile:false});await click('.mini-track');await click('.now-overlay .cover-face');
 assert(await evaluate("document.querySelector('.now-overlay .artwork-flip').classList.contains('flipped')"));
 assert.equal(await evaluate("document.querySelectorAll('.now-overlay .lyric-line').length"),report.lines);
 assert(await evaluate("document.documentElement.scrollWidth<=innerWidth+1"));
 await capture('lyrics-rail-mobile');report.checks.push('Mobile expanded player retains WP cover-to-lyrics flip and same lyrics');
 }
 else {await click('.player-bar [aria-label="暂停"]');report.checks.push('Restart loads downloaded lyrics from local cache');}
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);process.exitCode=1;console.error(JSON.stringify(report));await capture('lyrics-rail-failure');}
finally{await fs.writeFile(path.join(out,'lyrics-rail-'+mode+'-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
