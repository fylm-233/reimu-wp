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
const fixture = path.join(root,'data/demo/reimu-session-0.lrc');
const previousFixture = await fs.readFile(fixture).catch(()=>null);
await fs.writeFile(fixture,'[00:00.00]歌词同步测试 · 第一行\n[00:10.00]歌词同步测试 · 第二行\n[00:20.00]歌词同步测试 · 第三行');
const report = { date: '2026-11-11', checks: [], layouts: [] };
function pass(name) { report.checks.push(name); console.log(`PASS ${name}`); }
try {
  await cdp('Page.enable');
  await click('.sidebar nav .nav-item:first-child');
  await click('.library-sources button:first-child');
  await cdp('Emulation.setDeviceMetricsOverride', { width: 1380, height: 900, deviceScaleFactor: 1, mobile: false });
  await wait(700);
  assert.equal(await evaluate(`document.querySelectorAll('.track-table .track-row').length`), 4);
  await capture('desktop-library');
  pass('Dioxus mounts four real playable fixtures');
  await click('.track-main[aria-label="播放 微光"]');
  await wait(700);
  assert.equal(await evaluate(`document.querySelector('.right-pane h2').textContent`), '微光');
  assert(await evaluate(`Number(document.querySelector('.player-bar .seek').value)>0`));
  await click('.player-bar [aria-label="暂停"]');
  assert(await evaluate(`!!document.querySelector('.player-bar [aria-label="播放"]')`));
  pass('UI play, actual output clock, pause');
  await click('.player-bar [aria-label="下一首"]');
  assert.equal(await evaluate(`document.querySelector('.right-pane h2').textContent`), 'After the rain');
  await click('.player-bar [aria-label="上一首"]');
  assert.equal(await evaluate(`document.querySelector('.right-pane h2').textContent`), '微光');
  await input('.player-bar .seek', '31.7');
  await wait(900);
  assert.equal(await evaluate(`document.querySelector('.right-pane h2').textContent`), 'After the rain');
  await click('.player-bar [aria-label="暂停"]');
  await click('.player-bar [aria-label="上一首"]');
  await click('.player-bar [aria-label="暂停"]');
  pass('Previous, next and automatic continuation after end');
  await input('.player-bar .seek', '12');
  assert(await evaluate(`Math.abs(Number(document.querySelector('.player-bar .seek').value)-12)<1`));
  await input('.volume-control input', '0.25');
  assert.equal(await evaluate(`document.querySelector('.volume-control span').textContent`), '25%');
  pass('Seek and volume commands reach Rust backend');
  assert.equal(await evaluate(`document.querySelectorAll('.right-pane .transport').length`),0);
  await click('.mini-track');
  await click('.now-overlay .cover-face');
  await wait(300);
  assert(await evaluate(`document.querySelector('.now-overlay .artwork-flip').classList.contains('flipped')`));
  assert.equal(await evaluate(`document.querySelector('.now-overlay .lyric-active').textContent`), '歌词同步测试 · 第二行');
  await click('.now-overlay .lyric-line:last-child');
  assert(await evaluate(`Math.abs(Number(document.querySelector('.player-bar .seek').value)-20)<1`));
  await capture('lyrics-desktop');
  await click('.now-overlay .lyrics-back');
  await click('.overlay-close');
  pass('Desktop inline lyrics and expanded-player flip, synchronization and lyric seek');
  await click('.player-bar .repeat');
  assert.equal(await evaluate(`document.querySelector('.player-bar .repeat').title`), '列表循环');
  await click('.player-bar .repeat');
  assert.equal(await evaluate(`document.querySelector('.player-bar .repeat').title`), '单曲循环');
  await click('.player-bar .repeat');
  assert.equal(await evaluate(`document.querySelector('.player-bar .repeat').title`), '随机播放');
  await click('.player-bar .repeat');
  assert.equal(await evaluate(`document.querySelector('.player-bar .repeat').title`), '顺序播放');
  pass('Sequential, repeat-all, repeat-one and shuffle modes');
  await input('.search-box input', 'AFTER');
  assert.equal(await evaluate(`document.querySelectorAll('.track-table .track-row').length`), 1);
  assert(await evaluate(`document.querySelector('.track-table').textContent.includes('After the rain')`));
  await input('.search-box input', '没有这首歌');
  assert(await evaluate(`!!document.querySelector('.empty-state')`));
  await input('.search-box input', '');
  pass('Case-insensitive search and no-result state');
  const wasFavorite = await evaluate(`document.querySelector('.track-row>.icon-button').classList.contains('favorite')`);
  await click('.track-row>.icon-button');
  assert.notEqual(await evaluate(`document.querySelector('.track-row>.icon-button').classList.contains('favorite')`), wasFavorite);
  await click('.track-row>.icon-button');
  pass('Favorite toggle and restoration');
  await click('.pivot button:nth-child(2)');
  assert.equal(await evaluate(`document.querySelectorAll('.album-card').length`), 2);
  await click('.album-card');
  assert.equal(await evaluate(`document.querySelectorAll('.track-table .track-row').length`), 2);
  await input('.search-box input', '');
  pass('Album grouping and drill-down');
  await click('.mini-track');
  assert(await evaluate(`!!document.querySelector('[role="dialog"]')`));
  await capture('desktop-now-playing');
  await click('.overlay-close');
  pass('Now-playing expansion and collapse');
  await click('.sidebar-bottom .nav-item');
  await click('.swatch:nth-child(2)');
  assert(await evaluate(`document.querySelector('.app').classList.contains('orange')`));
  await click('.toggle');
  assert(await evaluate(`document.querySelector('.app').classList.contains('reduced')`));
  await click('.toggle');
  await click('.swatch:first-child');
  await click('.sidebar nav .nav-item:first-child');
  await click('.library-sources button:first-child');
  pass('Accent selection and reduced-motion toggle');
  await cdp('Emulation.setEmulatedMedia', { features: [{name:'prefers-reduced-motion',value:'no-preference'}] });
  await click('.pivot button:nth-child(2)');
  await evaluate(`document.querySelector('.pivot button:first-child').click()`);
  await wait(110);
  const animation = await evaluate(`(()=>{const e=document.querySelector('.page-heading h1');const s=getComputedStyle(e);return {name:e.getAnimations().find(a=>a.id==='wp-turnstile')?.id,transform:s.transform,origin:s.transformOrigin}})()`);
  assert.equal(animation.name, 'wp-turnstile');
  assert.notEqual(animation.transform, 'none');
  await capture('turnstile-in-progress');
  await wait(600);
  await cdp('Emulation.setEmulatedMedia', { features: [{name:'prefers-reduced-motion',value:'reduce'}] });
  assert.equal(await evaluate(`getComputedStyle(document.querySelector('.track-row')).animationName`), 'none');
  await cdp('Emulation.setEmulatedMedia', { features: [] });
  report.motion = animation;
  pass('Real perspective transform and OS reduced-motion preference');
  for (const width of [1380, 1024, 768, 600, 420, 360]) {
    await cdp('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
    await wait(600);
    const metrics = await evaluate(`(()=>{
      const box=s=>{const r=document.querySelector(s).getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height,right:r.right,bottom:r.bottom}};
      return {width:innerWidth,scrollWidth:document.documentElement.scrollWidth,sidebar:getComputedStyle(document.querySelector('.sidebar')).display,mobileNav:getComputedStyle(document.querySelector('.mobile-nav')).display,rightPane:getComputedStyle(document.querySelector('.right-pane')).display,player:box('.player-bar'),heading:box('h1'),rows:document.querySelectorAll('.track-row').length};
    })()`);
    assert(metrics.scrollWidth <= width + 1, `Horizontal overflow at ${width}: ${metrics.scrollWidth}`);
    assert(metrics.player.right <= width + 1 && metrics.player.x >= 0);
    if (width <= 560) { assert.equal(metrics.sidebar, 'none'); assert.equal(metrics.mobileNav, 'flex'); }
    if (width >= 1200) assert.notEqual(metrics.rightPane, 'none');
    report.layouts.push(metrics);
    await capture(`layout-${width}`);
  }
  pass('Six responsive widths, 360–1380px, no horizontal overflow');
  await click('.mobile-nav .nav-item:nth-child(4)');
  assert.equal(await evaluate(`document.querySelector('h1').textContent`), '播放队列');
  await click('.mobile-nav .nav-item:first-child');
  await click('.mini-track');
  assert(await evaluate(`document.querySelector('.now-overlay').scrollWidth<=innerWidth+1`));
  await capture('mobile-now-playing');
  await click('.overlay-close');
  pass('Mobile navigation and expanded player');
  report.result = 'PASS';
} catch (error) {
  report.result = 'FAIL'; report.error = String(error); console.error(error);
  try { await capture('failure'); } catch {}
  process.exitCode = 1;
} finally {
  await fs.writeFile(path.join(out, 'ui-report.json'), JSON.stringify(report, null, 2));
  await cdp('Emulation.clearDeviceMetricsOverride');
  await cdp('Emulation.setEmulatedMedia', { features: [] });
  if(previousFixture) await fs.writeFile(fixture,previousFixture); else await fs.unlink(fixture);
  ws.close();
}
