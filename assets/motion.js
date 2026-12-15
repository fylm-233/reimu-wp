// Route transitions and asynchronous cloud cards have separate owners.
// Cloud cards start their CSS animation when mounted, before their first paint.
if (!window.reimuEnter) {
  const revisions = new Map();
  const enteredPages = new Set();
  const running = new WeakMap();
  const cancel = () => document.getAnimations().filter(a=>a.id==='wp-turnstile').forEach(a=>a.cancel());
  matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change',event=>{
    if(event.matches) cancel();
  });
  window.reimuEnter = () => {
    const replay=!!window.reimuReplay;window.reimuReplay=false;
    if(replay)cancel();
    const scope = replay?'.workspace':document.querySelector('.now-overlay') ? '.now-overlay-inner' : '.workspace';
    const revision = (revisions.get(scope)||0)+1;
    revisions.set(scope,revision);
    requestAnimationFrame(() => {
      if(revisions.get(scope)!==revision)return;
      const root=document.querySelector(scope);
      if(!root)return;
      const page=root.dataset.page;
      const includeHeading=replay||(scope==='.workspace'&&!enteredPages.has(page));
      if(scope==='.workspace')enteredPages.add(page);
      if(matchMedia('(prefers-reduced-motion: reduce)').matches||document.querySelector('.app.reduced')){cancel();return;}
      // Persistent navigation is chrome: only the content beneath it turns.
      const staticChrome='.library-sources,.pivot,.cloud-tabs,[role="tablist"],[data-motion-static]';
      const selector='.page-heading>*,.hero,.section-line,.table-head,.track-row,.album-card,.empty-state,.setting-row,.settings-page>h2,.cloud-search,.cloud-account,.library-account,.cloud-error,.cloud-pagination,.online-queue-row,.now-panel>*,.queue-note'+(replay?',.playlist-header,.cloud-track,.cloud-playlists .album-card':'');
      const all=[...root.querySelectorAll(selector)].filter(el=>!el.closest(staticChrome)&&!el.querySelector(staticChrome)&&(replay||!el.matches('.cloud-track,.cloud-playlists .album-card,.local-virtual .track-row'))&&(includeHeading||!el.matches('.page-heading>*')));
      const selected=new Set(all);
      const bounds=root.getBoundingClientRect();
      const top=bounds.top;
      const height=Math.max(1,Math.min(bounds.bottom,innerHeight)-top);
      // Batch all layout reads before any transform/compositing writes.
      const targets=all.filter(el=>{
        for(let p=el.parentElement;p&&p!==root;p=p.parentElement)if(selected.has(p))return false;
        return !['running','pending'].includes(running.get(el)?.playState);
      }).map(el=>({el,rect:el.getBoundingClientRect()})).filter(({rect:r})=>r.height>0&&r.width>0&&r.bottom>bounds.top&&r.top<Math.min(bounds.bottom,innerHeight)).map(({el,rect})=>{
        const position=Math.max(0,Math.min(1,(rect.top-top)/height));
        return {el,duration:Math.round(350+position*270),delay:Math.round(position*120)};
      });
      targets.forEach(({el,duration,delay})=>{
        el.style.transformOrigin='left center';
        el.style.willChange='transform,opacity';
        el.dataset.motionDuration=duration;
        el.dataset.motionDelay=delay;
        const a=el.animate([
          {transform:'perspective(1200px) rotateY(72deg)',opacity:0},
          {transform:'perspective(1200px) rotateY(0deg)',opacity:1}
        ],{duration,delay,easing:'cubic-bezier(.12,.82,.18,1)',fill:'backwards'});
        a.id='wp-turnstile';running.set(el,a);
        const release=()=>{if(running.get(el)===a){el.style.willChange='';running.delete(el);}};
        a.addEventListener('finish',release,{once:true});
        a.addEventListener('cancel',release,{once:true});
      });
    });
  };
}
window.reimuEnter();
