// Bounded virtual viewport, one-time viewport entry and shared cover transition.
if(!window.reimuPlaylistMotion){
 window.reimuPlaylistMotion=true;
 const reduced=()=>matchMedia('(prefers-reduced-motion: reduce)').matches||document.querySelector('.app.reduced');
 const bound=new WeakSet();const roots=new Set();const seen=new Map();let flight=null;
 const finish=()=>{if(!flight)return;flight.clone.remove();if(flight.target)flight.target.style.visibility='';clearTimeout(flight.timer);flight=null;};
 document.addEventListener('click',event=>{
  const card=event.target.closest('.cloud-playlists .album-card');if(!card)return;
  finish();const source=card.querySelector('img');if(!source||reduced())return;
  const rect=source.getBoundingClientRect();const clone=source.cloneNode();
  Object.assign(clone.style,{position:'fixed',left:`${rect.left}px`,top:`${rect.top}px`,width:`${rect.width}px`,height:`${rect.height}px`,margin:'0',zIndex:100,pointerEvents:'none',objectFit:'cover',transformOrigin:'0 0'});
  clone.className='playlist-cover-flight';document.body.append(clone);
  flight={clone,rect,target:null,timer:setTimeout(finish,2500)};
 },true);
 const bind=()=>{
  if(flight?.target&&!flight.target.isConnected)finish();
  for(const r of roots){if(!r.isConnected){r._reimuResize?.disconnect();r._reimuEntries?.disconnect();r._reimuUnbind?.();roots.delete(r);}}
  const workspace=document.querySelector('.workspace');
  document.querySelectorAll('.virtual-tracks').forEach(root=>{if(root._lastResource!==root.dataset.resource){root._lastResource=root.dataset.resource;workspace.scrollTop=0;}});
  const target=document.querySelector('.playlist-destination');
  if(flight&&!flight.target&&target){
   flight.target=target;target.style.visibility='hidden';const r=target.getBoundingClientRect(),f=flight;
   const a=f.clone.animate([{transform:'none'},{transform:`translate(${r.left-f.rect.left}px,${r.top-f.rect.top}px) scale(${r.width/f.rect.width},${r.height/f.rect.height})`}],{duration:520,easing:'cubic-bezier(.18,.8,.2,1)',fill:'forwards'});
   a.id='playlist-cover-morph';a.finished.catch(()=>{}).then(()=>{if(flight===f)finish();});
  }
  document.querySelectorAll('.virtual-tracks').forEach(root=>{
   if(!bound.has(root)){
    bound.add(root);roots.add(root);
    let resource='';let frame=0;
    const update=()=>{frame=0;const height=parseInt(getComputedStyle(root).getPropertyValue('--cloud-row-height'))||84;const count=Number(root.dataset.count)||0;
     if(resource!==root.dataset.resource){resource=root.dataset.resource;}
     const position=Math.max(0,workspace.getBoundingClientRect().top-root.getBoundingClientRect().top);
     const value=`${Math.max(0,Math.min(Math.max(0,count-40),Math.floor(position/height)-6))},${height}`;
     const input=root.querySelector('.virtual-offset');if(input&&input.value!==value){input.value=value;input.dispatchEvent(new Event('input',{bubbles:true}));}
    };
    const scroll=()=>{if(!frame)frame=requestAnimationFrame(update);};
    workspace.addEventListener('scroll',scroll,{passive:true});root._reimuUnbind=()=>{workspace.removeEventListener('scroll',scroll);if(frame)cancelAnimationFrame(frame);};
    const resize=new ResizeObserver(update);resize.observe(workspace);resize.observe(root);root._reimuResize=resize;root._reimuUpdate=update;
   }
   root._reimuUpdate();
   const key=root.dataset.resource||'';if(!seen.has(key)){if(seen.size>12)seen.delete(seen.keys().next().value);seen.set(key,new Set());}
   const ids=seen.get(key);
   if(!root._reimuEntries){root._reimuEntries=new IntersectionObserver(entries=>entries.forEach(({target:el,isIntersecting})=>{
    if(!isIntersecting)return;root._reimuEntries.unobserve(el);root._pending?.delete(el);const k=root.dataset.resource||'';const set=seen.get(k);const id=el.dataset.song;
    if(set?.has(id)){el.style.opacity='1';return;}set?.add(id);el.style.opacity='1';
    if(!reduced()){const a=el.animate([{transform:'perspective(1000px) rotateY(35deg)',opacity:0},{transform:'perspective(1000px) rotateY(0deg)',opacity:1}],{duration:380,delay:flight?350:0,easing:'cubic-bezier(.15,.8,.2,1)',fill:'backwards'});a.id='playlist-row-enter';}
   }),{root:workspace,threshold:0.06});}
   root._pending??=new Set();for(const el of root._pending){if(!root.contains(el)){root._reimuEntries.unobserve(el);root._pending.delete(el);}}
   root.querySelectorAll('.cloud-track,.track-row').forEach(el=>{if(!el.dataset.observed){el.dataset.observed='true';el.style.opacity=ids.has(el.dataset.song)||reduced()?'1':'0';root._reimuEntries.observe(el);root._pending.add(el);}});
  });
 };
 let scheduled=false;new MutationObserver(()=>{if(!scheduled){scheduled=true;requestAnimationFrame(()=>{scheduled=false;bind();});}}).observe(document.querySelector('.workspace'),{childList:true,subtree:true});
 window.reimuBindPlaylist=bind;
}
window.reimuBindPlaylist();
