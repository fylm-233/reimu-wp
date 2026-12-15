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
const report={checks:[],layouts:[],motion:[]};
async function visible(selector){return evaluate(`(()=>{const e=document.querySelector(${JSON.stringify(selector)});if(!e)return false;const r=e.getBoundingClientRect();return getComputedStyle(e).display!=='none'&&r.width>0&&r.x>=0&&r.right<=innerWidth+1})()`);}
async function waitFor(expression,timeout=30000){const end=Date.now()+timeout;while(Date.now()<end){if(await evaluate(expression))return;await wait(100);}throw Error('Timeout: '+expression);}
async function motionCheck(selector,label){
 await evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
 await wait(110);
 const result=await evaluate(`(()=>{const nodes=[...document.querySelectorAll('.workspace [data-motion-duration]')];const live=nodes.map(e=>({name:e.className,y:e.getBoundingClientRect().y,duration:+e.dataset.motionDuration,delay:+e.dataset.motionDelay,transform:getComputedStyle(e).transform,running:e.getAnimations().some(a=>a.id==='wp-turnstile'&&a.playState==='running')}));return live.filter(e=>e.running)})()`);
 assert(result.length>0,'Missing turnstile on '+label);assert(result.some(e=>e.transform.startsWith('matrix3d')));
 const sorted=result.sort((a,b)=>a.y-b.y);
 assert(sorted[sorted.length-1].duration>=sorted[0].duration);
 report.motion.push({label,targets:result.length,top:sorted[0].duration,bottom:sorted[sorted.length-1].duration});
 await wait(800);
}
try {
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await waitFor(`document.querySelectorAll('.track-table .track-row').length===3 && document.querySelector('.scan-status')?.textContent.includes('重复 3')`);
 report.scan=await evaluate(`document.querySelector('.scan-status').textContent`);
 report.checks.push('Recursive folder discovery, uppercase extension, ignored sidecars and repeat-scan deduplication');
 assert(await visible('[aria-label="添加音乐文件夹"]'));
 await motionCheck('.sidebar-bottom .nav-item','settings');
 assert(await evaluate(`document.querySelector('.import-options').textContent.includes('扫描文件夹')`));
 await motionCheck('.sidebar nav .nav-item:nth-child(3)','favorites');
 await motionCheck('.sidebar nav .nav-item:nth-child(4)','queue');
 await motionCheck('.sidebar nav .nav-item:nth-child(2)','discover');
 await motionCheck('.sidebar nav .nav-item:first-child','library');
 await motionCheck('.pivot button:nth-child(2)','album pivot');
 await motionCheck('.pivot button:first-child','song pivot');
 report.checks.push('All main pages and pivots use top-fast bottom-slow perspective entry');
 await click('.track-main');await wait(400);if(await evaluate(`!!document.querySelector('.player-bar [aria-label="暂停"]')`))await click('.player-bar [aria-label="暂停"]');
 for(const width of [3440,1920,1380,1024,768,600,420,360,320]){
 await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(400);
 const m=await evaluate(`(()=>{const rect=s=>{const r=document.querySelector(s).getBoundingClientRect();return{x:r.x,w:r.width,right:r.right,cx:r.x+r.width/2}};return{width:innerWidth,overflow:document.documentElement.scrollWidth,bar:rect('.player-bar'),transport:rect('.bar-center .transport'),play:rect('.bar-center .play-button'),seek:rect('.bar-center .seek')}})()`);
 assert(m.overflow<=width+1);assert(Math.abs(m.play.cx-width/2)<2,'play center at '+width);assert(m.seek.right<=width+1);
 assert(await visible('.bar-center [aria-label="上一首"]'));assert(await visible('.bar-center [aria-label="下一首"]'));assert(await visible('.bar-center .repeat'));
 report.layouts.push(m);await capture('player-layout-'+width);
 }
 assert(report.layouts[0].seek.w>report.layouts[3].seek.w);
 report.checks.push('Centered transport, adaptive seek and all controls visible at 320–3440px');
 const before=await evaluate(`document.querySelector('.mini-track strong').textContent`);
 await click('.bar-center [aria-label="下一首"]');await wait(400);
 assert.notEqual(await evaluate(`document.querySelector('.mini-track strong').textContent`),before);
 await click('.bar-center [aria-label="上一首"]');
 assert.equal(await evaluate(`document.querySelector('.mini-track strong').textContent`),before);
 const order=await evaluate(`document.querySelector('.bar-center .repeat').title`);await click('.bar-center .repeat');
 assert.notEqual(await evaluate(`document.querySelector('.bar-center .repeat').title`),order);
 if(await evaluate(`!!document.querySelector('.bar-center [aria-label="暂停"]')`))await click('.bar-center [aria-label="暂停"]');
 report.checks.push('Actual mobile previous, next, pause and playback-order actions');
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await click('.sidebar-bottom .nav-item');await click('.toggle');await click('.sidebar nav .nav-item:first-child');
 assert(!await evaluate(`document.querySelector('.workspace').getAnimations({subtree:true}).some(a=>a.id==='wp-turnstile')`));
 await click('.sidebar-bottom .nav-item');await click('.toggle');
 report.checks.push('Reduced-motion disables shared turnstile');
 report.result='PASS';console.log(JSON.stringify(report));
}catch(e){report.result='FAIL';report.error=String(e);console.error(report);process.exitCode=1;await capture('motion-folder-failure');}
finally{await fs.writeFile(path.join(out,'motion-folder-player-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
