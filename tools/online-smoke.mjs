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
async function until(expression, timeout=45000){const deadline=Date.now()+timeout;while(Date.now()<deadline){if(await evaluate(expression))return;await wait(250);}throw Error('Timed out: '+expression);}
const settled=`!document.querySelector('.cloud-results[aria-busy="true"]')`;
try {
 await cdp('Page.enable');
 await cdp('Emulation.setDeviceMetricsOverride',{width:1380,height:900,deviceScaleFactor:1,mobile:false});
 await click('.sidebar nav .nav-item:nth-child(2)');
 await input('[aria-label="网易云搜索"]','海阔天空');
 await evaluate(`document.querySelector('.cloud-search').requestSubmit()`);
 await until(`${settled} && !!document.querySelector('.cloud-track')`);
 report.checks.push('Live search returned songs');
 console.log('Search results:',await evaluate(`document.querySelectorAll('.cloud-track').length`));
 const first=await evaluate(`document.querySelector('.cloud-song strong').textContent`);
 await capture('netease-search');
 await click('.cloud-song');
 await until(`document.querySelector('.right-pane h2').textContent===${JSON.stringify(first)} && !!document.querySelector('.player-bar [aria-label="暂停"]')`,90000);
 await until(`document.querySelector('.right-pane .rail-art img')?.naturalWidth>0`);
 await until(`Number(document.querySelector('.player-bar .seek').value)>0.2`);
 report.playback=await evaluate(`({title:document.querySelector('.right-pane h2').textContent,position:document.querySelector('.player-bar .seek').value,coverLoaded:document.querySelector('.right-pane .rail-art img').naturalWidth>0})`);
 assert(report.playback.coverLoaded); console.log(JSON.stringify(report.playback));
 await click('.player-bar [aria-label="暂停"]');
 report.lyricLines=await evaluate(`document.querySelectorAll('.right-pane .lyric-line').length`);
 assert(report.lyricLines>0);
 await capture('netease-lyrics');
 report.checks.push('Real online playback, decoded artwork and synchronized lyrics');
 await click('.player-bar [aria-label="打开播放队列"]');
 assert.equal(await evaluate(`document.querySelectorAll('.workspace .online-queue-row').length`),30);
 const firstId=await evaluate(`document.querySelector('.right-pane .now-panel').dataset.songId`);
 await click('.player-bar [aria-label="下一首"]');
 await until(`!document.querySelector('.network-notice')?.textContent.includes('正在加载') && !document.querySelector('.cloud-status')?.textContent.includes('正在加载')`,90000);
 await until(`document.querySelector('.right-pane .now-panel').dataset.songId!==${JSON.stringify(firstId)} && !!document.querySelector('.player-bar [aria-label="暂停"]')`,90000);
 assert(await evaluate(`document.querySelector('.right-pane h2').textContent!=='微光'`));
 if(await evaluate(`!!document.querySelector('.player-bar [aria-label="暂停"]')`))await click('.player-bar [aria-label="暂停"]');
 report.checks.push('Online queue contains search context and next stays online');
 await click('.sidebar nav .nav-item:nth-child(2)');
 await input('[aria-label="网易云搜索"]','海阔天空');
 await evaluate(`document.querySelector('.cloud-search').requestSubmit()`);
 await until(`${settled} && !!document.querySelector('.cloud-track')`);
 await click('.cloud-track-links button:first-child');
 await until(`${settled} && document.querySelector('.section-line h2').textContent==='专辑曲目'`);
 assert(await evaluate(`document.querySelectorAll('.cloud-track').length>0`));
 report.checks.push('Album API drill-down');
 await click('.cloud-track-links button:nth-child(2)');
 await until(`${settled} && document.querySelector('.section-line h2').textContent==='艺人热门歌曲'`);
 assert(await evaluate(`document.querySelectorAll('.cloud-track').length>0`));
 report.checks.push('Artist API drill-down');
 await click('.cloud-tabs button:nth-child(2)');
 await until(`${settled} && !!document.querySelector('.cloud-playlists .album-card')`);
 report.checks.push('Live charts returned playlists');
 await click('.cloud-playlists .album-card');
 await until(`${settled} && !!document.querySelector('.cloud-track')`);
 report.checks.push('Playlist detail returned tracks');
 await capture('netease-playlist');
 for(const width of [1380,1024,768,600,420,360]){
 await cdp('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false});await wait(350);
 const m=await evaluate(`({width:innerWidth,scrollWidth:document.documentElement.scrollWidth,mainScroll:document.querySelector('.workspace').scrollWidth,mainWidth:document.querySelector('.workspace').clientWidth})`);
 assert(m.scrollWidth<=width+1);assert(m.mainScroll<=m.mainWidth+1);report.layouts.push(m);await capture('netease-'+width);
 }
 report.checks.push('Cloud pages responsive at six widths');
 report.result='PASS';
} catch(e){report.result='FAIL';report.error=String(e);report.visibleError=await evaluate(`document.querySelector('.cloud-error')?.textContent`);console.error(report);process.exitCode=1;await capture('netease-failure');}
finally{await fs.writeFile(path.join(out,'online-report.json'),JSON.stringify(report,null,2));await cdp('Emulation.clearDeviceMetricsOverride');ws.close();}
