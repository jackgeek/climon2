// PROTOTYPE, throwaway (#2594): the Start session dialog in the web view, on top of look.js. Nothing here is real.
'use strict';
const SDV=['A','B','C'],SDN={A:'A form',B:'Command first',C:'Fields and a side list'};
let sdv=SDV.includes((Q.get('d')||'').toUpperCase())?Q.get('d').toUpperCase():'A';
RELAYS[2].state='Linked';RELAYS[2].version='0.9.1';
S.forEach((s,i)=>s.cwd=['~/dev/climon2','~/dev/climon2.worktrees/2594','~/dev/shop/web','/var/log','~/dev/shop','~/src/vt','~'][i]||'~');
const OWNDIR={local:'~/dev/climon2',laptop:'/Users/me',yak:'C:\\Users\\me',buildbox:'/srv/build'};
const EXTRAD={local:['~/dev/climon2.worktrees/2594','/var/log','~/dev/shop','~'],laptop:['~/dev/shop/web','~/dev/shop/api'],yak:['C:\\Users\\me\\src\\climon2'],buildbox:['~/src/vt']};
const RECENT0={local:['cargo test --workspace','claude','vim notes.txt','tail -f /var/log/server.log',"bash -c 'cargo build && ./deploy.sh staging'",'btop','git log --oneline --graph','python3 -m http.server 8139','npm run dev'],
 laptop:['npm run dev','claude --continue','psql shop_dev','vim notes.txt'],yak:['pwsh','cargo test --workspace','cmd /c "dir /s | more"'],buildbox:['make all']};
let recent=JSON.parse(JSON.stringify(RECENT0));
const P={rule:'each',recents:'ok',slow:false,fail:false,say:Q.has('say')};  // what the prototype's menu sets
let D=null,sdEl=null,sdBack=null,noSess=false;
const live_=$('<div id="sdlive" role="status" aria-live="polite"></div>');document.body.append(live_);
const sayBox=$('<div id="sdsay"></div>');document.body.append(sayBox);
function say(t){live_.textContent=t;heard('» '+t)}
function heard(t){sayBox.append(Object.assign(document.createElement('div'),{textContent:t}));while(sayBox.children.length>40)sayBox.firstChild.remove();sayBox.scrollTop=1e9;sayBox.style.display=P.say?'block':'none'}

const linked=()=>RELAYS.filter(r=>r.state=='Linked').map(r=>r.name);
const isUp=m=>m=='local'||linked().includes(m);
const dirsOf=m=>[...new Set([OWNDIR[m],...S.filter(s=>(s.machine||'local')==m&&s.cwd).map(s=>s.cwd),...(EXTRAD[m]||[])])];
function sub(q,t){const a=q.toLowerCase(),b=t.toLowerCase(),at=b.indexOf(a);if(at>=0)return [...a].map((_,i)=>at+i);
  const ix=[];let j=0;for(let i=0;i<b.length&&j<a.length;i++)if(b[i]==a[j]){ix.push(i);j++}return j==a.length?ix:null}
// The entries a field offers: filtered only once the user has typed in it since its list was last chosen from.
function offers(f){const all=f=='machine'?['local',...linked()]:f=='dir'?dirsOf(D.machine):f=='cmd'?(P.recents=='ok'?recent[D.machine]||[]:[]):[];
  const q=D.filt==f?D[f].trim():'';if(!q)return all.map(t=>({t,ix:[]}));
  return all.map((t,n)=>({t,n,ix:sub(q,t)})).filter(x=>x.ix).sort((a,b)=>span(a.ix)-span(b.ix)||a.n-b.n)}
const span=ix=>ix[ix.length-1]-ix[0]-ix.length;
const hasClear=f=>f=='cmd'&&P.recents=='ok'&&(recent[D.machine]||[]).length>0&&D.filt!='cmd';
function emptyText(f){if(f!='cmd')return D.filt==f?'No suggestion matches. What you typed is used as it is.':'Nothing to suggest';
  if(P.recents=='unreadable')return `Recent commands on ${D.machine} could not be read: permission denied`;
  if(P.recents=='off')return `Recent commands are turned off on ${D.machine}`;
  return (recent[D.machine]||[]).length?'No recent command matches. What you typed is used as it is.':`No recent commands on ${D.machine}`}

// ---------------------------------------------------------------- the dialog's parts
const lab=(id,t)=>`<label for="sd-${id}" id="sdl-${id}">${t}</label>`;
const box=(id,ro,ph)=>`<div class="bx dd"><input type="text" id="sd-${id}" data-f2="${id}" class="${ro?'':'mono'}" role="combobox" aria-autocomplete="${ro?'none':'list'}" aria-haspopup="listbox" aria-expanded="false" aria-controls="sdo-${id}" aria-describedby="sde-${id}" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" ${ro?'readonly':''} placeholder="${ph||''}"><button class="chev" tabindex="-1" data-chev="${id}" aria-label="Show suggestions">${ic('down',16)}</button><div class="slot" data-slot="${id}" style="display:contents"></div></div><div class="er" id="sde-${id}"></div>`;
const F={
 machine:()=>`<div class="fl" data-fl="machine">${lab('machine','Machine')}${box('machine',true)}</div>`,
 dir:()=>`<div class="fl" data-fl="dir">${lab('dir','Working directory')}${box('dir')}</div>`,
 cmd:()=>`<div class="fl cmdfl" data-fl="cmd">${lab('cmd','Command')}${box('cmd',false,'Your shell')}</div>`,
 name:()=>`<div class="fl" data-fl="name">${lab('name','Name')}<div class="bx"><input type="text" id="sd-name" data-f2="name" maxlength="64" placeholder="Optional" autocomplete="off" spellcheck="false" aria-describedby="sde-name"></div><div class="er" id="sde-name"></div></div>`,
 colour:()=>`<div class="fl" data-fl="colour"><span class="lb" id="sdl-colour">Colour <span id="sd-cname"></span></span><div class="sws" id="sd-colour" tabindex="0" role="listbox" aria-orientation="horizontal" aria-labelledby="sdl-colour">${COLOURS.map(c=>`<span role="option" id="sdc-${c||'none'}" data-c2="${c}" aria-label="${cname(c)}" title="${cname(c)}" class="${c?'':'no'} ${c=='black'?'blk':''}" style="background:${c?`var(--${c})`:'transparent'}">${c?'':'∅'}</span>`).join('')}</div></div>`,
 det:()=>`<div class="fl" data-fl="det"><span class="lb gap"></span><label class="ck"><input type="checkbox" id="sd-det" aria-describedby="sd-ds sde-det">Detached</label><div class="ds" id="sd-ds"></div><div class="er" id="sde-det"></div></div>`};
const LAY={
 A:()=>`<div class="body">${F.machine()}${F.dir()}${F.cmd()}${F.name()}${F.colour()}${F.det()}<p class="msg" role="alert"></p></div>`,
 B:()=>`<div class="body">${F.cmd()}<div class="rest">${F.machine()}${F.dir()}${F.name()}${F.colour()}<div class="wide">${F.det()}</div></div><p class="msg" role="alert"></p></div>`,
 C:()=>`<div class="body"><div class="lft">${F.machine()}${F.dir()}${F.cmd()}${F.name()}${F.colour()}${F.det()}<p class="msg" role="alert"></p></div><div class="rgt"><div class="hd2" id="sd-hd2"></div><div class="pq"><input type="text" class="mono" id="sd-pq" data-pq aria-labelledby="sd-hd2" autocomplete="off" autocapitalize="off" spellcheck="false"><button class="btn pri" id="sd-use">Done</button></div><div class="slot" data-slot="side" style="display:contents"></div></div></div>`};

function openStart(){if(lost())return;closeOv(true);closeStart(true);
  D={machine:'local',dir:OWNDIR.local,from:'given',kept:{},cmd:'',name:'',colour:'',det:true,open:null,hi:-1,filt:null,busy:0,err:null,msg:'',lostNote:''};
  build();sdEl.querySelector('#sd-cmd').focus();heard('Start session, dialog')}
function build(){if(sdEl)sdEl.remove();if(sdBack)sdBack.remove();
  sdBack=$('<div id="sdback"></div>');sdBack.onmousedown=e=>e.preventDefault();       // it holds a form: a click outside does nothing
  sdEl=$(`<div class="sd v${sdv}" role="dialog" aria-modal="true" aria-labelledby="sd-t"><h3><span id="sd-t">Start session</span><button class="x" id="sd-x" title="Close (Esc)" aria-label="Close">${ic('dismiss',16)}</button></h3>${LAY[sdv]()}<div class="ft"><span class="hint">Enter: Launch · Down: suggestions</span><button class="btn" id="sd-cancel">Cancel</button><button class="btn pri" id="sd-go">Launch</button></div></div>`);
  app.append(sdBack,sdEl);wire();draw2()}
function closeStart(quiet){if(!sdEl)return;sdEl.remove();sdBack.remove();sdEl=sdBack=null;if(D)D.gone=true;D=null;if(!quiet){render();focusInput()}}

const fel=f=>sdEl.querySelector('#sd-'+(f=='det'?'det':f));
function draw2(){if(!D)return;const q=s=>sdEl.querySelector(s);
  for(const f of ['machine','dir','cmd','name']){const i=fel(f),v=f=='machine'&&!isUp(D.machine)?`${D.machine}: ${RELAYS.find(r=>r.name==D.machine).state}`:D[f];if(i.value!=v)i.value=v;
    const bad=D.err&&D.err.f==f;i.setAttribute('aria-invalid',!!bad);i.closest('.fl').classList.toggle('bad',!!bad||(f=='machine'&&!isUp(D.machine)));q('#sde-'+f).textContent=bad?D.err.t:''}
  q('#sd-det').checked=D.det;q('#sde-det').textContent=D.err&&D.err.f=='det'?D.err.t:'';
  q('#sd-ds').textContent=D.det?`Runs with no window on ${D.machine=='local'?'this machine':D.machine}.`:`Also opens a terminal window on ${D.machine=='local'?'the desktop of the machine that serves this page':D.machine+"'s desktop"}.`;
  q('#sd-cname').textContent=D.colour?`(${cname(D.colour)})`:'(none)';
  sdEl.querySelectorAll('[data-c2]').forEach(x=>{const on=x.dataset.c2==D.colour;x.classList.toggle('on',on);x.setAttribute('aria-selected',on);if(on)q('#sd-colour').setAttribute('aria-activedescendant',x.id)});
  const m=q('.msg'),t=!isUp(D.machine)&&!D.busy?`${D.machine} is not connected: ${RELAYS.find(r=>r.name==D.machine).reason||'link lost'}. What you entered is kept. Launch works again when it is back, or choose another machine.`:D.msg;if(m.textContent!=t)m.textContent=t;m.classList.toggle('info',!!D.busy);
  sdEl.classList.toggle('busy',D.busy>0);const go=q('#sd-go');go.innerHTML=D.busy?'<span class="spin"></span>Launching':'Launch';go.setAttribute('aria-disabled',D.busy>0||!isUp(D.machine));
  q('#sd-cancel').textContent=D.busy?'Stop waiting':'Cancel';lists2()}
function listHtml(f){const it=offers(f),o=it.map((x,i)=>`<div class="o ${i==D.hi&&D.open==f?'hi':''}" role="option" id="sdi-${f}-${i}" aria-selected="${i==D.hi&&D.open==f}" data-o="${i}"><span class="tx ${f=='machine'?'':'mono'}">${[...x.t].map((c,k)=>x.ix.includes(k)?`<b>${esc(c)}</b>`:esc(c)).join('')}</span>${f=='dir'&&i==0&&D.filt!='dir'?`<span class="nt">${D.machine=='local'?'this web monitor':'its relay'}</span>`:''}${f=='cmd'?`<button class="rm" tabindex="-1" data-rm="${i}" aria-label="Remove ${esc(x.t)}" title="Remove (Delete)">${ic('dismiss',14)}</button>`:''}</div>`).join('');
  return `<div class="sdl" role="listbox" id="sdo-${f}" aria-label="${f=='cmd'?'Recent commands on '+esc(D.machine):f=='dir'?'Directories on '+esc(D.machine):'Machines'}" data-l="${f}">${o||`<div class="em">${esc(emptyText(f))}</div>`}${hasClear(f)?`<div class="o clr ${D.hi==it.length&&D.open==f?'hi':''}" role="option" id="sdi-${f}-${it.length}" data-o="${it.length}"><span class="tx">Clear recent commands…</span></div>`:''}</div>`}
function lists2(){const side=sdv=='C';
  sdEl.querySelectorAll('[data-slot]').forEach(s=>{const f=s.dataset.slot;
    if(f=='side'){const g=D.side||'cmd';s.innerHTML=/^(machine|dir|cmd)$/.test(g)?listHtml(g):'<div class="em" style="color:var(--fg2)">Nothing to choose from for this field.</div>';sdEl.querySelector('#sd-hd2').textContent={machine:'Machines',dir:'Directories on '+D.machine,cmd:'Recent commands on '+D.machine}[g]||'';return}
    const on=!side&&(D.open==f||(sdv=='B'&&f=='cmd'));s.innerHTML=on?listHtml(f):''});
  for(const f of ['machine','dir','cmd']){const i=fel(f),op=D.open==f;i.setAttribute('aria-expanded',op);if(op&&D.hi>=0)i.setAttribute('aria-activedescendant',`sdi-${f}-${D.hi}`);else i.removeAttribute('aria-activedescendant')}
  const h=sdEl.querySelector('.sdl .hi');if(h)h.scrollIntoView({block:'nearest'})}
function openList(f,hi){D.open=f;if(sdv=='C'&&!isWide()&&!sdEl.classList.contains('pick')){sdEl.classList.add('pick');const p=sdEl.querySelector('#sd-pq');p.value=D[f];p.readOnly=f=='machine'}D.side=f;D.hi=hi??-1;lists2();const n=offers(f).length;say(n?`${n} suggestion${n==1?'':'s'}`:emptyText(f));if(D.hi>=0)sayHi()}
function sayHi(){const it=offers(D.open);heard(it[D.hi]?`${it[D.hi].t}, ${D.hi+1} of ${it.length}`:'Clear recent commands…')}
function shut(){sdEl.classList.remove('pick');D.open=null;D.hi=-1;lists2()}
function move(f,d){const n=offers(f).length+(hasClear(f)?1:0);if(D.open!=f)return openList(f,n?0:-1);if(!n)return;
  // past either end the highlight goes back to the field, so that what was typed can be launched again
  D.hi+=d;if(D.hi>=n)D.hi=-1;if(D.hi<-1)D.hi=n-1;lists2();if(D.hi>=0)sayHi()}
function choose(f,i){const it=offers(f);if(f=='cmd'&&i==it.length)return clearAll();const t=it[i]?.t;if(t==null)return;
  if(f=='machine')setMachine(t);else{D[f]=t;if(f=='dir')D.from='picked'}
  D.filt=null;D.err=null;D.msg='';D.open=null;D.hi=-1;const picking=sdEl.classList.contains('pick');sdEl.classList.remove('pick');draw2();const e=fel(f);if(picking||st.touch)return heard(`${t} chosen`);e.focus();if(!e.readOnly)e.setSelectionRange(t.length,t.length);heard(`${t} chosen`)}
function setMachine(m){if(m==D.machine)return;D.kept[D.machine]={dir:D.dir,from:D.from};
  if(P.rule=='each'){const k=D.kept[m];D.dir=k?k.dir:OWNDIR[m];D.from=k?k.from:'given'}
  else if(D.from!='typed'){D.dir=OWNDIR[m];D.from='given'}
  D.machine=m;say(`${m}. Working directory ${D.dir}`)}
function removeOne(i){const it=offers('cmd')[i];if(!it)return;const l=recent[D.machine];l.splice(l.indexOf(it.t),1);const n=offers('cmd').length;D.hi=n?Math.min(D.hi,n-1):-1;D.open='cmd';lists2();say(`Removed ${it.t}`)}
function clearAll(){confirmBox('Clear recent commands?',`<div class="sub">Removes all ${recent[D.machine].length} recent commands kept on ${esc(D.machine)}, for every monitor.</div>`,'Clear',()=>{recent[D.machine]=[];D.hi=-1;draw2();fel('cmd').focus();say(`No recent commands on ${D.machine}`)});
  const no=el('cno');no.onclick=()=>{closeConfirm();fel('cmd').focus()}}

// ---------------------------------------------------------------- launching
const shellSign=t=>{let q='';for(const c of t){if(q){if(c==q)q=''}else if(c=="'"||c=='"')q=c;else if('|&;<>()$*?`'.includes(c))return c}return q?'quote':''};
function refuse(f,t){D.busy=0;D.msg='';D.err={f,t};draw2();say(t);(fel(f)||fel('cmd')).focus()}
function launch(){if(D.busy)return;D.err=null;D.msg='';shut();
  if(!isUp(D.machine)){draw2();say(sdEl.querySelector('.msg').textContent);return}
  const b=shellSign(D.cmd),win=D.machine=='yak';
  if(!D.dir.trim())return refuse('dir','Enter a working directory.');
  if(!/^(\/|~(\/|$)|~\\|[A-Za-z]:\\)/.test(D.dir))return refuse('dir','Enter a full path, or one that starts with ~/.');
  if(b=='quote')return refuse('cmd','A quote is not closed.');
  if(b)return refuse('cmd',`${b} needs a shell. Quote it, or run ${win?'cmd /c "…"':"bash -c '…'"}`);
  D.busy=1;D.msg=`Starting on ${D.machine}…`;draw2();say(`Launching on ${D.machine}`);const me=D;
  setTimeout(()=>{if(D!=me||!D.busy)return;const m=D.machine,prog=D.cmd.trim().split(/\s+/)[0];
    if(!isUp(m)){D.busy=0;D.msg='';draw2();return}
    if(P.fail){P.fail=false;D.busy=0;D.msg=`climon2 on ${m} could not start the session: too many open files (125)`;draw2();fel('cmd').focus();return}
    if(/missing/.test(D.dir))return refuse('dir',`${D.dir} does not exist on ${m}.`);
    if(/^nope/.test(prog))return refuse('cmd',`${prog} was not found on ${m} (127).`);
    if(!D.det&&m=='yak')return refuse('det','yak has no desktop to open a window on. No session was started. Tick Detached to start it without a window.');
    done(m)},P.slow?8000:900)}
function done(m){const c=D.cmd.trim(),t=c||'bash';if(c&&P.recents=='ok'){const l=recent[m]=recent[m]||[];if(l.includes(c))l.splice(l.indexOf(c),1);l.unshift(c)}
  const s={name:D.name.trim(),colour:D.colour,title:t,status:'Running',ctl:true,machine:m=='local'?undefined:m,note:'',cwd:D.dir,buf:c?`${C(90,'(prototype) '+D.dir)}\r\n${c}\r\n`:`${D.dir} $ `,ts:1e9};
  noSess=false;S.push(s);const det=D.det;closeStart(true);st.sel=S.indexOf(s);resort();switchTo(S.indexOf(s));focusInput();heard(`${labelText(s)}, controlling`);if(!det)toast({html:`A terminal window opened on ${esc(m)} too`})}
function giveUp(){const m=D.machine;closeStart();toast({html:`Stopped waiting. If it starts on ${esc(m)}, the session is in the list.`})}
const leave=()=>D.busy?giveUp():closeStart();

// ---------------------------------------------------------------- mouse, touch and keys
function wire(){const phonePick=()=>sdv=='C'&&!isWide();
  sdEl.addEventListener('mousedown',e=>{const c=e.target.closest('.o,.chev,.rm');if(c)e.preventDefault()});
  sdEl.addEventListener('click',e=>{e.stopPropagation();const t=e.target;if(t.closest('#sd-x,#sd-cancel'))return leave();if(t.closest('#sd-go'))return launch();if(t.closest('#sd-use'))return shut();if(D.busy)return;
    const rm=t.closest('[data-rm]');if(rm){D.hi=-1;return removeOne(+rm.dataset.rm)}
    const o=t.closest('[data-o]');if(o){const f=o.closest('[data-l]').dataset.l;choose(f,+o.dataset.o);sdEl.classList.remove('pick');return}
    const ch=t.closest('[data-chev]');const f=ch?ch.dataset.chev:t.dataset&&t.dataset.f2;
    if(ch||f=='machine'){const was=D.open==f;if(ch&&!(st.touch||!isWide()))fel(f).focus();return was?shut():openList(f)}
    const c=t.closest('[data-c2]');if(c){D.colour=c.dataset.c2;fel('colour').focus();draw2();return}
    if(phonePick()&&/^(dir|cmd)$/.test(f||''))openList(f)});
  sdEl.addEventListener('input',e=>{e.stopPropagation();const f=e.target.dataset.f2||('pq' in e.target.dataset?D.side:'');if(!f)return;D[f]=e.target.value;if(D.err&&D.err.f==f)D.err=null;D.msg='';
    if(f=='dir')D.from='typed';if(f=='dir'||f=='cmd'){D.filt=D[f].trim()?f:null;openList(f)}draw2()});
  sdEl.querySelector('#sd-det').addEventListener('change',e=>{D.det=e.target.checked;if(D.err&&D.err.f=='det')D.err=null;draw2();heard(sdEl.querySelector('#sd-ds').textContent)});
  sdEl.addEventListener('focusin',e=>{const t=e.target,f=t.dataset.f2;if('pq' in t.dataset||t.id=='sd-use')return;if(D.open&&f!=D.open)D.open=null,D.hi=-1;if(f||t.id=='sd-colour')D.side=f||'colour';lists2();
    heard({machine:`Machine, combo box, ${D.machine}`,dir:`Working directory, combo box, ${D.dir}`,cmd:`Command, combo box, ${D.cmd||'Your shell, blank'}`,name:`Name, edit, ${D.name||'Optional, blank'}`,colour:`Colour, list box, ${cname(D.colour)}`}[f||t.id.slice(3)]||(t.id=='sd-det'?`Detached, check box, ${D.det?'ticked':'not ticked'}. ${sdEl.querySelector('#sd-ds').textContent}`:t.textContent.trim()+', button'))})}
window.addEventListener('keydown',e=>{if(!D||document.getElementById('back2'))return;const t=e.target,k=e.key,f=t.dataset&&t.dataset.f2;e.stopImmediatePropagation();
  const eat=()=>e.preventDefault();
  if(k=='Escape'){eat();if(D.open){sdEl.classList.remove('pick');return shut()}return leave()}
  if(k=='Tab'){eat();const l=[...sdEl.querySelectorAll('input,.sws,.ft .btn')].filter(x=>x.offsetParent),i=l.indexOf(t);l[i<0?0:(i+(e.shiftKey?-1:1)+l.length)%l.length].focus();return}
  if(D.busy){if(!(t.tagName=='BUTTON'&&(k=='Enter'||k==' ')))eat();return}
  if(t.id=='sd-colour'){const i=COLOURS.indexOf(D.colour);let j=i;if(k=='ArrowLeft'||k=='ArrowRight'){const d=k=='ArrowLeft'?-1:1;j=i<9?(i+d+9)%9:9+(i-9+d+8)%8}else if(k=='ArrowUp'||k=='ArrowDown')j=i==0?0:i<9?i+8:i-8;else if(k=='Enter'){eat();return launch()}else return;eat();D.colour=COLOURS[j];draw2();heard(cname(D.colour));return}
  if(t.id=='sd-det'){if(k=='Enter'){eat();launch()}return}
  if(!f)return;const combo=f!='name';
  if(combo&&(k=='ArrowDown'||k=='ArrowUp')){eat();return move(f,k=='ArrowDown'?1:-1)}
  if(f=='machine'&&k==' '){eat();return D.open==f?choose(f,Math.max(0,D.hi)):openList(f,0)}
  if(k=='Enter'){eat();return D.open==f&&D.hi>=0?choose(f,D.hi):launch()}
  if(k=='Delete'&&f=='cmd'&&D.open=='cmd'&&D.hi>=0&&D.hi<offers('cmd').length){eat();removeOne(D.hi)}},true);

// ---------------------------------------------------------------- the ways in: the command, the drawer's heading, the phone's sheet, an empty monitor
PREFIX.S='session.start';CMDS.splice(3,0,['session.start','Start session']);
{const g=run;run=function(id){return id=='session.start'?(unavailable(id)?toast({html:esc(unavailable(id))}):openStart()):g(id)}}
const plus='<svg class="fi" viewBox="0 0 20 20" width="20" height="20" aria-hidden="true"><path d="M10 4v12M4 10h12" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" fill="none"/></svg>';
const plusB=()=>`<button data-run="session.start" title="Start session (${esc(keysFor('session.start'))})" aria-label="Start session">${plus}</button>`;
{const g=renderSide;renderSide=function(){g();const h=side.querySelector('.hd>span:last-child');if(h)h.insertAdjacentHTML('afterbegin',plusB());else side.querySelector('.xp').insertAdjacentHTML('afterend',plusB().replace('<button','<button class="xp"'));if(noSess)side.querySelectorAll('.row,.dot').forEach(x=>x.remove());
  const o=el('nosess');if(noSess&&!o)tw.append($('<div id="nosess"><div>No sessions to show.</div><button class="btn pri" data-run="session.start">Start session</button></div>'));if(!noSess&&o)o.remove()}}
{const g=BUILD.large;BUILD.large=function(o){const e=g(o);if(isWide())e.querySelector('h3 .x').insertAdjacentHTML('beforebegin',`<button class="btn" style="margin:10px 28px 0 auto" data-run="session.start">Start session</button>`);
  else e.querySelector('.split').insertAdjacentHTML('beforebegin',`<button class="btn pri" style="margin:12px 12px 4px;flex:none" data-run="session.start">Start session</button>`);return e}}

// ---------------------------------------------------------------- prototype controls
const bar2=$(`<div id="sdp"><button id="sdf" title="Fold">●</button><button data-p="prev">◀</button><b></b><button data-p="next">▶</button><button data-p="open">Open</button><button data-p="menu">Scenes</button><button data-p="say">Spoken</button></div>`),menu2=$('<div id="sdm"></div>');document.body.append(bar2,menu2);
function setV(v){sdv=v;const u=new URL(location);u.searchParams.set('d',v);history.replaceState(null,'',u);bar2.querySelector('b').textContent=`${v}: ${SDN[v]}`;if(D){const f=document.activeElement.id;D.open=null;D.hi=-1;build();(sdEl.querySelector('#'+(f||'sd-cmd'))||fel('cmd')).focus()}}
const SC=[['The chosen relay',[['lose','Its link is lost'],['back','Its link comes back']]],
 ['Launches',[['fail','The next launch fails'],['slow','Launches take 8 s',()=>P.slow]]],
 ['Recent commands',[['ok','Readable',()=>P.recents=='ok'],['reset','Fill them again'],['unreadable','Cannot be read',()=>P.recents=='unreadable'],['off','Turned off',()=>P.recents=='off']]],
 ['Changing Machine',[['each','Each machine keeps its own directory',()=>P.rule=='each'],['keep','A typed directory stays, a picked one goes',()=>P.rule=='keep']]],
 ['Page',[['none','No sessions',()=>noSess],['phone','Phone layout'],['wide','Wide layout'],['auto','Layout by width']]]];
const drawM=()=>{menu2.innerHTML=SC.map(([t,l])=>`<b>${t}</b>${l.map(([k,n,on])=>`<button data-s2="${k}" class="${on&&on()?'on':''}">${n}</button>`).join('')}`).join('')+'<b>Try</b>Command <code>nope</code> (not found), <code>ls | wc</code> (needs a shell); directory <code>/missing</code>; untick Detached on yak (no desktop).'};
function scene(k){if(k=='lose'||k=='back'){const m=D&&D.machine!='local'?D.machine:'laptop',r=RELAYS.find(r=>r.name==m);r.state=k=='lose'?'Link lost':'Linked';r.reason=k=='lose'?'the relay stopped answering':'';
   if(D){if(k=='lose'&&D.busy&&D.machine==m){D.busy=0;D.msg=''}draw2();if(k=='lose'&&D.machine==m)say(`${m} is not connected`);else if(D.machine==m){say(`${m} is connected again`)}}render()}
  else if(k=='fail')P.fail=true;else if(k=='slow')P.slow=!P.slow;else if(k=='reset'){recent=JSON.parse(JSON.stringify(RECENT0));P.recents='ok'}
  else if(k=='ok'||k=='unreadable'||k=='off')P.recents=k;else if(k=='each'||k=='keep')P.rule=k;else if(k=='none'){noSess=!noSess;render()}
  else go({layout:k=='auto'?null:k,d:sdv});if(D)draw2();drawM()}
document.addEventListener('mousedown',e=>{if(e.target.closest('#sdp,#sdm'))e.preventDefault()},true);
bar2.onclick=e=>{e.stopPropagation();if(e.target.id=='sdf')return bar2.classList.toggle('min');const p=e.target.dataset.p,i=SDV.indexOf(sdv);if(p=='prev')setV(SDV[(i+2)%3]);if(p=='next')setV(SDV[(i+1)%3]);if(p=='open')openStart();if(p=='say'){P.say=!P.say;sayBox.style.display=P.say?'block':'none'}if(p=='menu'){drawM();menu2.style.display=menu2.style.display=='block'?'none':'block'}};
menu2.onclick=e=>{e.stopPropagation();const k=e.target.dataset.s2;if(k)scene(k)};
setV(sdv);render();if(Q.has('open'))setTimeout(openStart,100);
