// PROTOTYPE, throwaway (#1139). See README.md. Everything but xterm.js is fake.
'use strict';
window.onerror=(m,s,l,c)=>{const e=document.getElementById('err');e.style.display='block';e.textContent+=`${m} @${l}:${c}\n`};
const Q=new URLSearchParams(location.search);
const V=['A','B','C','D'].includes((Q.get('variant')||'').toUpperCase())?Q.get('variant').toUpperCase():'D';
// D is the owner's pick from A, B and C (2026-12-16): C's floating bar and frame on a wide screen with B's sidebar and badge,
// A's bar and sheets on a phone, B's Settings panel, A's pairing page and icon.
const SET=V=='B'||V=='D',PV=V=='D'?'A':V,ICON=(V=='D'?'a':V.toLowerCase());
const NAMES={A:'Bar on top, one Browsers dialog',B:'Bar at the bottom, a Settings panel',C:'Floating bar and a frame, commands only',D:'Your pick from A, B and C'};
const PAGESTATE=Q.get('state')||'';
document.body.classList.add('v'+V);
// Fluent UI System Icons, drawn inline. ic(name, shown size): uses the 24 px drawing from 24 px up, else the 20 px one.
const ic=(n,z=20)=>{const d=FLUENT[n],k=z>=24&&d[24]?24:d[20]?20:+Object.keys(d)[0];return `<svg class="fi" viewBox="0 0 ${k} ${k}" width="${z}" height="${z}" fill="currentColor" aria-hidden="true">${d[k].map(p=>`<path d="${p}"/>`).join('')}</svg>`};
// ?hl= tries other highlights for the wide lists: 0 the light bar with outlines, 1 a blue fill (the owner's choice), 2 a ring, 3 the session's own colour
document.body.classList.add('hl'+(['0','1','2','3'].includes(Q.get('hl'))?Q.get('hl'):'1'));
const $=h=>{const t=document.createElement('template');t.innerHTML=h.trim();return t.content.firstChild};
const esc=s=>String(s??'').replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
const app=document.getElementById('app'),page=document.getElementById('page');

// ---------------------------------------------------------------- fake data
const E='\x1b',C=(n,s)=>`${E}[${n}m${s}${E}[0m`;
const log=Array.from({length:240},(_,i)=>`${C(90,'12:0'+(i%10)+':'+String(i%60).padStart(2,'0'))} ${i%17==0?C(33,'WARN'):C(32,'INFO')} request ${1000+i} handled in ${(i*7)%93}ms`).join('\r\n');
const S=[
 {name:'api',colour:'cyan',title:'vim notes.txt',status:'Running',ctl:true,note:'Deploys from main.\nAsk Sam before killing it.',buf:`$ ls\r\n${C(34,'src')}  ${C(34,'docs')}  Cargo.toml  README.md\r\n$ cargo build\r\n   ${C(32,'Compiling')} climon2-web v0.1.0\r\n    ${C(32,'Finished')} dev profile in 4.2s\r\n$ `},
 {name:'',colour:'',title:'cargo test --workspace',status:'Running',ctl:true,note:'',buf:`   ${C(32,'Compiling')} climon2-vt v0.1.0\r\n     ${C(32,'Running')} unittests src/lib.rs\r\n\r\nrunning 412 tests\r\n`+'.'.repeat(60)+'\r\n'},
 {name:'web',colour:'magenta',title:'npm run dev',status:'Running',ctl:true,machine:'laptop',note:'Port 5173.',buf:`  ${C(35,'VITE')} v6.0.1  ready in 212 ms\r\n\r\n  ➜  Local:   http://localhost:5173/\r\n`},
 {name:'logs',colour:'yellow',title:'tail -f server.log',status:'Idle',ctl:true,cut:true,note:'Long scrollback: scroll to the top to see the cut.',buf:log+'\r\n'},
 {name:'deploy',colour:'green',title:'./deploy.sh staging',status:'Succeeded',ctl:false,final:true,note:'',buf:`Uploading… done\r\nMigrating… done\r\n${C(32,'Deployed staging in 48s')}\r\n`},
 {name:'',colour:'',title:'make all',status:'Link lost',ctl:false,machine:'buildbox',down:true,note:'',buf:`$ make all\r\ncc -O2 -c main.c\r\ncc -O2 -c vt.c\r\n`},
 {name:'dash',colour:'blue',title:'btop',status:'Running',ctl:true,tooLarge:true,note:'',buf:''},
];
const RELAYS=[
 {name:'buildbox',state:'Link lost',version:'0.9.0',addr:'10.0.0.7:7222',last:'2026-12-16',fp:'5f2c 91ab 0d3e 77c4',paired:'2026-11-30',reason:'the relay stopped answering',next:'dialling again in 12 s'},
 {name:'laptop',state:'Linked',version:'0.9.1',addr:'laptop.lan:7222',last:'2026-12-16',fp:'91d0 4be2 77aa 0c15',paired:'2026-12-03'},
 {name:'yak',state:'Disconnected',version:'-',addr:'yak.lan:7222',last:'2026-12-10',fp:'c3a1 5e08 b9f2 6d47',paired:'2026-11-12',reason:'disconnected here',next:'Reconnect dials it again'},
];
const ADDRS=['https://k3x9q2-7280.euw.devtunnels.ms','http://localhost:7280'];
const BROWSERS=[
 {id:'5f2c91ab',name:'Chrome on Linux',me:true,paired:'2026-12-02',views:2,since:'11:52',addr:ADDRS[0],notif:'off'},
 {id:'0d3e77c4',name:'Safari on iPhone, Home Screen',paired:'2026-12-09',views:1,since:'12:04',addr:ADDRS[0],notif:'on'},
 {id:'a91b3c02',name:'Edge on Windows',paired:'2026-11-20',views:0,lastUsed:'2026-12-04',addr:ADDRS[0],notif:'broken'},
 {id:'77e0b5d1',name:'Firefox on Linux',paired:'2026-12-01',views:0,lastUsed:'2026-12-15',addr:ADDRS[1],notif:'off'},
];
const PASSKEYS=[{name:'iCloud Keychain',added:'2026-12-09',used:'2026-12-12'}];
// owner, 2026-12-17: all 16 ANSI colours. Black and bright black are new: the daemon and the terminal monitor have fourteen today.
const COLOURS=['','black','red','green','yellow','blue','magenta','cyan','white','bblack','bred','bgreen','byellow','bblue','bmagenta','bcyan','bwhite'];
const BR=new Set(['bblack','bred','bgreen','byellow','bblue','bmagenta','bcyan','bwhite']),cname=c=>!c?'none':BR.has(c)?'bright '+c.slice(1):c;
const FONTS=[['System','ui-monospace,Menlo,Consolas,monospace'],['JetBrains Mono','"JetBrains Mono",monospace'],['Adwaita Mono','"Adwaita Mono",monospace']];

const forced=Q.get('layout');
const isWide=()=>forced?forced=='wide':innerWidth>=700;
const st={sel:0,mode:'Direct',mods:{Ctrl:0,Alt:0,Shift:0},prefix:false,ov:null,ovKey:null,last:'',rail:false,hidden:false,bell:false,
 font:isWide()?13:12,fontI:+(Q.get('font')??(V=='D'?1:0))%3,scrolled:false,ann:null,annMsg:'',
 conn:'ok',gone:false,lostFor:0,nextIn:1,attempt:0,trying:false,asof:'',barNote:'',
 nf:{on:false,hide:false,scene:'allow',msg:''},touch:matchMedia('(pointer: coarse) and (hover: none)').matches||Q.has('touch')};
// The logo over black on every load: held 1 s, faded over 0.6 s, as climon 1 does. Its fade is CSS in index.html, so it needs no script.
{const sp=document.getElementById('splash');if(sp){if(Q.has('nosplash'))sp.remove();else{sp.addEventListener('animationend',()=>sp.remove());setTimeout(()=>sp.remove(),1700)}}}
const cur=()=>S[st.sel];
// The agreed order (session-status.md): needs attention, running, idle, failed, completed, not connected; newest status change first.
const PRIO=s=>s.down?7:s.status=='Needs attention'?1:s.status=='Running'?3:s.status=='Idle'?4:s.status=='Failed'?5:s.status=='Succeeded'?6:7;
// PROTOTYPE: ?sessions=<n> adds made-up sessions up to n in all (Scenes has the choices), to try a long list
const MANY=Math.min(200,+Q.get('sessions')||0);
{const T=['htop','ssh db-replica','psql orders','docker compose up','kubectl logs -f api','pytest -x','npm test -- --watch','tail -f access.log','rsync -av photos/ nas:','ffmpeg -i talk.mov talk.mp4','terraform plan','redis-cli monitor','claude','git rebase -i main','python train.py --epochs 40','./backup.sh nightly','journalctl -fu nginx','cargo clippy --workspace','make test','node server.js'],
  N=['db','','worker','','infra','queue','','ml','backup','','proxy','lint'],CO=['','red','green','yellow','blue','magenta','cyan','white','bred','bgreen','byellow','bblue','bmagenta','bcyan','black','bblack'],
  STS=['Running','Running','Idle','Running','Needs attention','Idle','Succeeded','Failed','Running','Idle'],M=[undefined,undefined,undefined,'laptop',undefined,'laptop',undefined];
  for(let i=S.length;i<MANY;i++){const k=i-7,st_=STS[k%STS.length],nm=N[k%N.length],fin=st_=='Succeeded'||st_=='Failed';
    S.push({name:nm?nm+(k>=N.length?'-'+(1+Math.floor(k/N.length)):''):'',colour:nm?CO[1+k%(CO.length-1)]:'',title:T[k%T.length]+(k>=T.length?' #'+(1+Math.floor(k/T.length)):''),status:st_,ctl:!fin,final:fin,machine:M[k%M.length],note:k%5==0?'A made-up session, number '+(i+1)+'.':'',
      buf:`$ ${T[k%T.length]}\r\n${fin?(st_=='Failed'?C(31,'exited with status 1'):C(32,'done')):'…'}\r\n`})}}
let tick=0;S.forEach((s,i)=>s.ts=-i);
function resort(){const c=S[st.sel],a=st.ann&&S[st.ann.i];S.sort((x,y)=>PRIO(x)-PRIO(y)||y.ts-x.ts);st.sel=Math.max(0,S.indexOf(c));if(a)st.ann.i=S.indexOf(a)}
const setStatus=(s,v)=>{s.status=v;s.ts=++tick;resort()};
const clock=()=>new Date().toTimeString().slice(0,8);
const stClass=s=>'st-'+(s.down?'Link':s.status.split(' ')[0]);
const badge=m=>m?`<span class="badge"><bdi>${esc(m)}</bdi></span>`:'';
const colVar=c=>c?`var(--${c})`:'var(--line)';
const labVar=c=>c?`var(--${c}${c=='black'||c=='bblack'?'-t':''})`:'var(--fg)';   // a name in black could not be read on a dark screen: its text has a lighter grey
// owner, 2026-12-16: the wide header has no machine pill; the links slot at its right names the selected session's relay
const labelBare=s=>`${s.name?`<bdi style="color:${labVar(s.colour)}">${esc(s.name)}</bdi> • `:''}<bdi class="t">${esc(s.title)}</bdi>`;
const labelHtml=s=>`${badge(s.machine)}${s.name?`<bdi style="color:${labVar(s.colour)}">${esc(s.name)}</bdi> • `:''}<bdi class="t">${esc(s.title)}</bdi>`;
const labelText=s=>`${s.machine?s.machine+': ':''}${s.name?s.name+' • ':''}${s.title}`;
const live=s=>!s.final&&!s.down&&!s.tooLarge;
const ctlText=s=>!live(s)?(s.down||s.final?'Read-only':''):st.scrolled?'History':s.ctl?'Controlling':'Not controlling';
const stl=s=>`<span class="stl ${stClass(s)}">${esc(s.status)}</span>`;
const downRelays=()=>RELAYS.filter(r=>r.state!='Linked'&&r.state!='Disconnected');
const lost=()=>st.conn!='ok';

// ---------------------------------------------------------------- skeleton
app.innerHTML=`<div id="bar"></div><div id="main"><div id="side"></div><div id="col"><div id="top"></div>
 <div class="termwrap"><div id="term"></div><div id="toasts"></div><button class="chip" hidden>Copy selection</button></div>
 <div id="drawer"></div><div id="strip"></div><div id="keyrow"></div></div><div class="gone"></div></div>
 <textarea id="cap" autocapitalize="off" autocorrect="off" autocomplete="off" spellcheck="false"></textarea>`;
const el=id=>document.getElementById(id);
const bar=el('bar'),side=el('side'),top_=el('top'),strip=el('strip'),keyrow=el('keyrow'),drawer=el('drawer'),tw=app.querySelector('.termwrap'),cap=el('cap');
function applyLayout(){const w=isWide(),b=document.body.classList;const ch=b.contains('wide')!=w||!(b.contains('wide')||b.contains('phone'));
  b.toggle('wide',w);b.toggle('phone',!w);b.toggle('forcephone',forced=='phone');b.toggle('touch',st.touch);return ch}

// ---------------------------------------------------------------- terminal
const term=new Terminal({fontSize:st.font,fontFamily:FONTS[st.fontI][1],scrollback:2000,cursorBlink:true,disableStdin:true,theme:{background:'#14161b',foreground:'#d8dae0'}});
const fit=new FitAddon.FitAddon();term.loadAddon(fit);
function show(){term.reset();st.scrolled=false;term.write(cur().buf,()=>{term.scrollToBottom();render()})}
function fakeShell(s,data){
  const nm={'[A':'Up','[B':'Down','[C':'Right','[D':'Left','[H':'Home','[F':'End','[5~':'PgUp','[6~':'PgDn','[3~':'Del','[Z':'Shift+Tab'};let out='';
  for(const t of data.match(/\x1b\[[0-9;]*[A-Za-z~]|\x1b[^\x1b]|[\s\S]/g)||[]){
    if(t=='\r')out+='\r\n$ ';else if(t=='\x7f')out+='\b \b';else if(t=='\t')out+=C(36,'⟨Tab⟩');else if(t=='\x1b')out+=C(36,'⟨Esc⟩');
    else if(t[0]=='\x1b'&&t[1]=='[')out+=C(36,'⟨'+(nm[t.slice(1)]||'ESC'+t.slice(1))+'⟩');
    else if(t[0]=='\x1b')out+=C(36,'⟨Alt+'+t[1]+'⟩');
    else if(t.charCodeAt(0)<32)out+=C(33,'^'+String.fromCharCode(t.charCodeAt(0)+64));else out+=t}
  s.buf+=out;term.write(out);term.scrollToBottom();st.scrolled=false}
function sendBytes(b){const s=cur();
  if(lost()){flashBar();return}                       // input during a lost connection is discarded, never queued
  st.last=JSON.stringify(b);if(s.ctl&&live(s))fakeShell(s,b);render()}
term.onScroll(()=>{const b=term.buffer.active,sc=b.viewportY<b.baseY;if(sc!=st.scrolled||b.viewportY==0){st.scrolled=sc;renderTermExtras();renderTop();renderStrip()}});
term.onSelectionChange(()=>{tw.querySelector('.chip').hidden=!term.hasSelection()});
tw.querySelector('.chip').onclick=()=>{const t=term.getSelection();navigator.clipboard&&navigator.clipboard.writeText(t).catch(()=>{});term.clearSelection();toast({html:`Copied ${t.length} characters`})};
{let y=null,acc=0;   // one finger scrolls the scrollback
 tw.addEventListener('touchstart',e=>{y=e.touches[0].clientY;acc=0},{passive:true});
 tw.addEventListener('touchmove',e=>{if(y==null)return;const ny=e.touches[0].clientY;acc+=y-ny;y=ny;const n=Math.trunc(acc/15);if(n){acc-=n*15;term.scrollLines(n)}},{passive:true})}
tw.addEventListener('click',e=>{if(!st.ov&&!e.target.closest('button'))focusInput()});
const focusInput=()=>{if(!isWide()||st.touch)cap.focus()};
cap.value=' ';
cap.addEventListener('input',()=>{const v=cap.value;cap.value=' ';if(v.length<1)return press('Bksp',takeMods());typed(v.slice(1))});
function typed(str){if(st.ov)return;if((st.mods.Ctrl||st.mods.Alt||st.prefix)&&[...str].length==1){press(str,takeMods());return render()}sendBytes(str.replace(/\n/g,'\r'))}

// ---------------------------------------------------------------- keys and routing
const SPECIAL={Esc:'\x1b',Tab:'\t',Enter:'\r',Bksp:'\x7f',Up:'A',Down:'B',Right:'C',Left:'D',Home:'H',End:'F',PgUp:'5~',PgDn:'6~',Del:'3~',F1:'11~',F2:'12~',F3:'13~',F4:'14~',F5:'15~',F6:'17~',F7:'18~',F8:'19~',F9:'20~',F10:'21~',F11:'23~',F12:'24~'};
function bytes(k,m){
  if(k in SPECIAL){const v=SPECIAL[k];if(v.length==1&&v<' '||v=='\x7f')return (m.Alt?E:'')+v;
    const mod=1+(m.Shift?1:0)+(m.Alt?2:0)+(m.Ctrl?4:0);if(v.endsWith('~'))return E+'['+v.slice(0,-1)+(mod>1?';'+mod:'')+'~';return E+'['+(mod>1?'1;'+mod:'')+v}
  let c=k;if(m.Ctrl)c=String.fromCharCode(k.toUpperCase().charCodeAt(0)&31);return (m.Alt?E:'')+c}
// owner, 2026-12-18, for the TUI and the web view alike: every free default Ctrl key gives a command its own Direct key
// (Ctrl+B, E, F, K, L, O, R, U; Ctrl+H is Backspace in a terminal and cannot be one). Note and Exit keep the prefix alone.
const DIRECT={'Ctrl+P':'palette','Ctrl+S':'sessions.focus','Ctrl+G':'sessions.large','Alt+Down':'sessions.next','Alt+Up':'sessions.previous','Ctrl+Y':'clipboard.copy',
  'Ctrl+E':'session.annotations','Ctrl+O':'drawers.toggle','Ctrl+F':'attention.jump','Ctrl+L':'links.open','Ctrl+B':'keys.list','Ctrl+K':'session.delete',
  'Ctrl+R':'session.rename','Ctrl+U':'session.colour'};
// owner, 2026-12-18: one default key a command. Direct mode presses it alone; Prefixed mode presses the prefix then the same
// key, so it is the same key in both. Only a command with no free key has a prefix key of its own, and next and previous
// session keep prefix Down and Up too, for macOS, where Alt with an arrow arrives only when Option sends Alt.
const PREFIX={'1':'mode.direct','2':'mode.prefixed',Down:'sessions.next',Up:'sessions.previous',N:'session.note',Tab:'focus.next','Shift+Tab':'focus.previous'};
const keyId=(k,m)=>(m.Ctrl?'Ctrl+':'')+(m.Alt?'Alt+':'')+(k.length==1?k.toUpperCase():k);
// PROTOTYPE: ?prefix=<key> tries another prefix (client.escape_prefix): Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\, Ctrl+], Ctrl+^, Ctrl+_ or
// Ctrl+Space. The monitor shows Ctrl+] as Ctrl+5, Ctrl+^ as Ctrl+6 and Ctrl+_ as Ctrl+7 (keys.md, "Showing the prefix"); the key
// row's button says the same in the short form: ^ and the key.
const PKEY=(()=>{const p=(Q.get('prefix')||']').replace(/^ctrl[+ ]/i,''),k={'5':']','6':'^','7':'_',space:' '}[p.toLowerCase()]||p;return /^([A-Za-z]|[\]\[\\^_ ])$/.test(k)?k.toUpperCase():']'})();
const PFX=keyId(PKEY,{Ctrl:true}),PSHOW={']':'5','^':'6','_':'7',' ':'Space'}[PKEY]||PKEY,PFXSHOW='Ctrl+'+PSHOW,PFXLAB='^'+PSHOW;
function keysFor(id){const d=Object.keys(DIRECT).filter(k=>DIRECT[k]==id),p=Object.keys(PREFIX).filter(k=>PREFIX[k]==id).map(k=>PFXSHOW+' then '+k);
  if(id=='session.take_control')return 'T';if(id.startsWith('links.')&&id!='links.open')return {pair:'P',edit:'E',disconnect:'D',reconnect:'R',forget:'Delete'}[id.slice(6)]+' in the dialog';
  return (st.mode=='Direct'?d.concat(p):p.concat(d.map(k=>PFXSHOW+' then '+k)))[0]||''}
function press(k,m){m=m||{};const id=keyId(k,m);
  if(st.prefix){st.prefix=false;if(id==PFX)return sendBytes(bytes(PKEY,{Ctrl:true}));if(PREFIX[id])return run(PREFIX[id]);
    if(DIRECT[id])return st.mode=='Direct'?sendBytes(bytes(k,m)):run(DIRECT[id]);return sendBytes('\x1d'+bytes(k,m))}
  if(id==PFX){st.prefix=true;return render()}
  if(st.mode=='Direct'&&DIRECT[id])return run(DIRECT[id]);
  const s=cur();if(live(s)&&!s.ctl&&id=='T')return run('session.take_control');
  sendBytes(bytes(k,m))}
function takeMods(e){const m={Ctrl:!!st.mods.Ctrl||!!(e&&e.ctrlKey),Alt:!!st.mods.Alt||!!(e&&e.altKey),Shift:!!st.mods.Shift};for(const n in st.mods)if(st.mods[n]==1)st.mods[n]=0;return m}
const KEYNAMES={Escape:'Esc',ArrowUp:'Up',ArrowDown:'Down',ArrowLeft:'Left',ArrowRight:'Right',Backspace:'Bksp',PageUp:'PgUp',PageDown:'PgDn',Delete:'Del',Enter:'Enter',Tab:'Tab',Home:'Home',End:'End'};
const keyName=e=>e.key.length==1?e.key:KEYNAMES[e.key]||null;
document.addEventListener('keydown',e=>{
  if(e.metaKey||document.body.classList.contains('page'))return;
  const t=e.target,k=keyName(e),inField=t&&/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)&&t!=cap;
  if(!k)return;
  if(document.getElementById('back2')){if(k=='Esc'){e.preventDefault();closeConfirm()}return}
  if(st.ov){if(st.ovKey&&st.ovKey(e,k,inField)){e.preventDefault();return}
    if(k=='Tab'&&ovEl){const f=stops(ovEl);if(f.length){e.preventDefault();const i=f.indexOf(document.activeElement);f[i<0?(e.shiftKey?f.length-1:0):(i+(e.shiftKey?-1:1)+f.length)%f.length].focus()}return}   // Tab stays inside an open panel
    if((k=='Enter'||k==' ')&&t.getAttribute&&t.getAttribute('role')=='button'&&t.tagName!='BUTTON'){e.preventDefault();t.click();return}
    if(k=='Esc'){e.preventDefault();act('ov.esc')}return}
  if(st.prefix&&k=='Tab'){e.preventDefault();st.prefix=false;run(e.shiftKey?'focus.previous':'focus.next');render();return}   // the prefix took the Tab: it never reaches the session
  if(inChrome(t)){chromeKey(e,k,t,inField);return}
  if(inField){if(k=='Esc'){e.preventDefault();t.blur();if(st.ann)closeDrawer()}return}
  if(e.ctrlKey&&k.toLowerCase()=='v')return;
  e.preventDefault();press(k,takeMods(e));render()},true);
// ---------------------------------------------------------------- keyboard focus: in the session, or in the chrome
// owner, 2026-12-17 (a proposal to try; the promise is for the accessibility ticket). The keyboard is in one of two places.
// In the session every key goes to the session, Tab too; the prefix then Tab leaves it for the first area of the chrome.
// In the chrome (side panel, header, annotations drawer) Tab and Shift+Tab move through every control and wrap, never
// entering the session; arrows move inside a list or the colour picker; Esc goes back to the session. Nothing typed in
// the chrome reaches the session.
const FOC='button:not([tabindex="-1"]):not(:disabled),input,textarea,select,[tabindex="0"]';
const areas=()=>[side,top_,drawer].filter(a=>a.offsetParent!==null&&stops(a).length);
const stops=a=>[...a.querySelectorAll(FOC)].filter(x=>x.offsetParent!==null);
const inChrome=t=>!!(t&&t.closest&&t!=document.body&&t!=cap&&t.closest('#side,#top,#drawer'));
function focusSession(){const a=document.activeElement;if(a&&a!=document.body)a.blur();if(st.annAuto&&st.ann)closeDrawer();focusInput()}
function focusArea(d){
  const fromSession=!inChrome(document.activeElement);
  // owner, 2026-12-18: the prefix then Tab, from the session, always lands on the sessions panel at the selected session, as
  // in the TUI: a panel collapsed to the rail, or hidden with every drawer, comes back first.
  if(fromSession&&d>0&&isWide()&&(st.hidden||st.rail)){st.hidden=false;st.rail=false;render()}
  // owner, 2026-12-17: leaving the session for the chrome opens the annotations drawer, so Tab reaches it; a drawer opened
  // this way closes again when the keyboard goes back to the session. One the user opened stays as it was.
  if(fromSession&&!st.ann&&isWide()){st.annMsg='';st.ann={i:st.sel};st.annAuto=true;drawDrawer();render()}
  const A=areas(),a=document.activeElement,i=A.findIndex(x=>x.contains(a)),n=i<0?(d>0?0:A.length-1):i+d;
  if(n<0||n>=A.length)return focusSession();const f=stops(A[n]);(f.find(x=>x.matches('.row.sel,.dot.sel,input'))||f[0]).focus()}   // the side panel at its selected row, the drawer at the name
function chromeKey(e,k,t,inField){const id=keyId(k,{Ctrl:e.ctrlKey,Alt:e.altKey});
  if(st.prefix){e.preventDefault();st.prefix=false;if(PREFIX[id])run(PREFIX[id]);else if(DIRECT[id]&&st.mode!='Direct')run(DIRECT[id]);render();return}
  if(id==PFX){e.preventDefault();st.prefix=true;render();return}
  if(st.mode=='Direct'&&DIRECT[id]){e.preventDefault();run(DIRECT[id]);render();return}
  if(k=='Esc'){e.preventDefault();if(t.closest('#drawer'))closeDrawer();focusSession();return}
  const all=areas().flatMap(stops),go=d=>{const i=all.indexOf(t);all[(i+d+all.length)%all.length].focus()};
  if(k=='Tab'){e.preventDefault();go(e.shiftKey?-1:1);return}
  const sw=t.closest('.swt'),row=t.classList.contains('row')||t.classList.contains('dot');
  if(sw&&/^(Left|Right|Up|Down)$/.test(k)){e.preventDefault();const b=[...sw.querySelectorAll('button')],i=b.indexOf(t),h=(b.length+1)/2,top=i<h,
      // two rows: none and the eight colours, and under them the eight bright ones. Left and Right wrap within the row;
      // Up and Down go between a colour and its bright form, and do nothing on "none", which has no bright form
      j=k=='Left'||k=='Right'?(top?(i+(k=='Left'?-1:1)+h)%h:h+(i-h+(k=='Left'?-1:1)+h-1)%(h-1)):i==0?0:top?i+h-1:i-(h-1),n=b[j];if(j==i)return;
    act('ann.colour',{i:n.dataset.i,c:n.dataset.c});const on=drawer.querySelector('.swt .on');if(on)on.focus();return}
  if(row&&(k=='Up'||k=='Down')){e.preventDefault();const r=[...side.querySelectorAll('.row,.dot')];r[(r.indexOf(t)+(k=='Up'?-1:1)+r.length)%r.length].focus();return}
  if(k=='Enter'&&(sw||t.dataset.ann=='name')){e.preventDefault();go(1);return}                     // Enter in the name or on the colour moves on
  if((k=='Enter'||k==' ')&&t.tagName!='BUTTON'&&!inField){e.preventDefault();t.click();if(row){const r=side.querySelector('.row.sel,.dot.sel');if(r)r.focus()}return}}
// a redraw of an area keeps the focus on the control that had it
function keep(root,fn){const a=document.activeElement,i=root.contains(a)?stops(root).indexOf(a):-1,all=i<0&&root.contains(a)?[...root.querySelectorAll('.row,.dot,.swt button')].indexOf(a):-1;
  fn();if(i>=0){const f=stops(root);(f[i]||f[f.length-1])?.focus()}else if(all>=0)root.querySelectorAll('.row,.dot,.swt button')[all]?.focus()}
// a mouse click on a control of the chrome does not move the keyboard there: after a click on a button, typing still goes
// to the session (or stays in the field that had it). A click in the terminal takes the keyboard back to the session.
document.addEventListener('mousedown',e=>{const t=e.target;if(!t.closest)return;
  if(t.closest('.termwrap')&&inChrome(document.activeElement)){focusSession();return}
  if(t.closest('#side,#top,#drawer')&&!/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))e.preventDefault()},true);
document.addEventListener('focusin',()=>document.body.classList.toggle('chromefocus',inChrome(document.activeElement)));
document.addEventListener('focusout',()=>setTimeout(()=>document.body.classList.toggle('chromefocus',inChrome(document.activeElement))));
// owner, 2026-12-17: the phone layout cannot be pinched to zoom: the zoomed page hung off the screen. An iPhone ignores
// user-scalable=no, so the pinch gesture itself is refused, with touch-action in the style sheet for the browsers that honour it.
// owner, 2026-12-17: whether a phone can be pinched to zoom is a config.toml setting, off unless set (its name is for the
// configuration ticket). The prototype stands in for it with ?zoom=on.
const ZOOM=Q.get('zoom')=='on';document.body.classList.toggle('zoomok',ZOOM);
if(ZOOM)document.querySelector('meta[name=viewport]').content='width=device-width, initial-scale=1, interactive-widget=resizes-content';
for(const g of ['gesturestart','gesturechange','gestureend'])document.addEventListener(g,e=>{if(!ZOOM&&!isWide())e.preventDefault()},{passive:false});
document.addEventListener('touchmove',e=>{if(!ZOOM&&!isWide()&&e.touches.length>1)e.preventDefault()},{passive:false});
document.addEventListener('paste',e=>{if(st.ov||e.target!=document.body&&e.target!=cap)return;const t=e.clipboardData.getData('text');if(t){e.preventDefault();sendBytes(t.replace(/\n/g,'\r'))}});

// ---------------------------------------------------------------- commands
const CMDS=[
 ['palette','Command palette'],['mode.direct','Direct keys mode'],['mode.prefixed','Prefixed keys mode'],
 ['sessions.focus','Open sessions drawer'],['sessions.large','Open sessions list'],['sessions.next','Next session'],['sessions.previous','Previous session'],
 ['attention.jump','Jump to session needing attention'],['clipboard.copy','Copy session clipboard'],
 ['session.take_control','Take control'],['session.delete','Delete session'],['session.annotations','Edit annotations'],['session.rename','Rename session'],['session.colour','Colour session'],['session.note','Edit session note'],
 ['drawers.toggle','Hide all drawers'],['chrome.toggle','Toggle chrome'],['bell.toggle','Toggle bell'],['keys.list','Key bindings'],
 ['links.open','Monitor links'],['links.pair','Pair relay'],['links.edit','Edit relay'],['links.disconnect','Disconnect relay'],['links.reconnect','Reconnect relay'],['links.forget','Forget relay'],
 ['exit','Exit the monitor'],
 ['focus.next','Focus next area (web view)'],['focus.previous','Focus previous area (web view)'],
 ['web.composer','Compose text (web view)'],['web.select','Select and copy (web view)'],['web.font+','Larger font (web view)'],['web.font-','Smaller font (web view)'],
 ['web.settings','Settings (web view)'],['web.browsers','Paired browsers (web view)'],['web.pair','Pair a browser (web view)'],['web.notifications','Notifications (web view)'],['web.passkey','Add a passkey (web view)'],['web.forget','Forget this browser (web view)'],
];
const cmdName=id=>(CMDS.find(c=>c[0]==id)||[])[1];
const OFFLINE_OK=['focus.next','focus.previous','palette','keys.list','web.composer','web.font+','web.font-','session.annotations','session.rename','session.colour','session.note','drawers.toggle','web.settings','web.browsers','web.notifications'];
function unavailable(id){const s=cur();
  if(id=='chrome.toggle')return 'A web view has no chrome to switch';
  if(id=='exit')return 'A web view cannot stop the web monitor';
  if((id=='drawers.toggle'||id.startsWith('focus.'))&&!isWide())return 'Wide screens only';
  if(lost()&&!OFFLINE_OK.includes(id))return 'Not connected';
  if(id=='session.take_control'&&(s.ctl||!live(s)))return 'Not on the placeholder';
  if(id.startsWith('links.')&&id!='links.open'&&!(st.ov&&st.ov.kind=='links'))return LINKS_FIRST;
  return ''}
function run(id){
  if(unavailable(id)){toast({html:esc(unavailable(id))});return}
  const n=S.length;
  switch(id){
   case 'palette':return openOv('palette');
   case 'focus.next':return focusArea(1);case 'focus.previous':return focusArea(-1);
   case 'mode.direct':st.mode='Direct';break;case 'mode.prefixed':st.mode='Prefixed';break;
   case 'sessions.focus':if(isWide()){st.rail=!st.rail;break}return openOv('large');
   case 'sessions.large':return openOv('large');
   case 'sessions.next':return switchTo((st.sel+1)%n);case 'sessions.previous':return switchTo((st.sel+n-1)%n);
   case 'attention.jump':{const i=S.findIndex(s=>s.status=='Needs attention');if(i<0){toast({html:'No sessions need attention'});break}return switchTo(i)}
   case 'clipboard.copy':toast({html:'Copied 42 characters from '+esc(cur().name||cur().title)});break;
   case 'session.take_control':cur().ctl=true;break;
   case 'session.delete':{const s=cur();return confirmBox('Delete session?',`${labelHtml(s)}<div class="sub">Terminates the program and removes the session.</div>`,'Delete',()=>{S.splice(S.indexOf(s),1);st.sel=Math.min(st.sel,S.length-1);show()})}
   case 'session.annotations':return openAnn(st.sel);
   case 'session.rename':return openAnn(st.sel,'name');case 'session.colour':return openAnn(st.sel,'colour');case 'session.note':return openAnn(st.sel,'note');
   case 'drawers.toggle':st.hidden=!st.hidden;break;
   case 'bell.toggle':st.bell=!st.bell;toast({html:st.bell?'Bell on':'Bell off'});break;
   case 'keys.list':return openOv('keys');
   case 'links.open':return openOv('links');
   case 'links.pair':return act('link.pair');case 'links.edit':return act('link.edit');case 'links.disconnect':return act('link.disc');case 'links.reconnect':return act('link.reco');case 'links.forget':return act('link.forget');
   case 'web.composer':return openOv('composer');case 'web.select':return openOv('copybox');
   case 'web.font+':st.font=Math.min(40,st.font+1);term.options.fontSize=st.font;break;
   case 'web.font-':st.font=Math.max(8,st.font-1);term.options.fontSize=st.font;break;
   case 'web.settings':return openBrowsers('this');
   case 'web.browsers':return openBrowsers(SET?'browsers':'');
   case 'web.notifications':return V=='C'?openOv('notif',{cls:'pop',clear:true}):openBrowsers(SET?'notif':'');
   case 'web.pair':return openOv('pair');
   case 'web.passkey':return act('pk.add');case 'web.forget':return act('br.forget');
  }
  render()}
function switchTo(i){if(lost())return;closeOv(true);st.sel=i;const s=S[i];if(live(s))s.ctl=true;if(s.status=='Needs attention')setStatus(s,'Running');i=st.sel;   // an explicit choice takes control
  if(st.ann&&isWide()){st.ann.i=i;drawDrawer()}show()}

// ---------------------------------------------------------------- overlays
let ovEl=null,backEl=null;
function closeOv(quiet){if(ovEl)ovEl.remove();if(backEl)backEl.remove();ovEl=backEl=null;st.ov=null;st.ovKey=null;if(!quiet)render()}
// owner, 2026-12-17: where there is an on-screen keyboard, opening a sheet puts it away, so the sheet has the whole screen,
// and closing a sheet does not bring it up: it comes up when the user taps the session or the keyboard button.
// A sheet that starts with the cursor in a field of its own (Compose) has the keyboard, for that field.
function openOv(kind,opt){closeOv(true);st.ov={kind,opt:Object.assign({f:{}},opt||{})};drawOv();
  const a=document.activeElement;if((!isWide()||st.touch)&&a&&a!=document.body&&!(ovEl&&ovEl.contains(a)))a.blur()}
const sig=x=>x?[x.tagName,x.dataset.act,x.dataset.run,x.dataset.id,x.dataset.k,x.dataset.f,x.dataset.i].join('|'):'';
function drawOv(){if(!st.ov)return;const {kind,opt}=st.ov;
  // a redraw keeps the keyboard on the control that had it (a tab, a card, a switch), found again by what it does
  const pa=document.activeElement,was=ovEl&&ovEl.contains(pa)?{i:stops(ovEl).indexOf(pa),s:sig(pa)}:null;
  const ot=ovEl&&ovEl.querySelector('.tabs.scroll'),tsl=ot?ot.scrollLeft:null;
  if(ovEl)ovEl.remove();if(backEl)backEl.remove();st.ovKey=null;opt.lock=false;
  backEl=$('<div id="back"></div>');if(opt.clear)backEl.style.background='none';
  ovEl=BUILD[kind](opt);ovEl.classList.add('ov',kind);if(opt.cls)ovEl.classList.add(...opt.cls.split(' '));
  backEl.onmousedown=e=>{e.preventDefault();if(!opt.lock)closeOv()};        // web view rule: a tap outside closes; a form does not close
  ovEl.style.setProperty('--sc',colVar(cur()&&cur().colour));app.append(backEl,ovEl);render();
  {const nt=ovEl.querySelector('.tabs.scroll'),on=nt&&nt.querySelector('.on');if(nt){if(tsl!=null)nt.scrollLeft=tsl;   // the strip stays where it was scrolled to, and shows the chosen tab whole
    if(on){const a=on.offsetLeft,b=a+on.offsetWidth;if(a<nt.scrollLeft)nt.scrollLeft=Math.max(0,a-8);else if(b>nt.scrollLeft+nt.clientWidth)nt.scrollLeft=b-nt.clientWidth+8}}}
  // anything in a panel that a click works on can take the keyboard: Tab reaches it, Enter or Space presses it
  ovEl.querySelectorAll('[data-act],[data-run]').forEach(x=>{if(!/^(BUTTON|INPUT|SELECT|TEXTAREA|TR)$/.test(x.tagName)&&!x.classList.contains('it')){x.tabIndex=0;x.setAttribute('role','button')}});
  const f=ovEl.querySelector('[data-focus]');if(f&&(isWide()||f.dataset.focus=='always'))f.focus();
  if(was&&was.i>=0){const n=stops(ovEl),same=n[was.i]&&sig(n[was.i])==was.s?n[was.i]:n.find(x=>sig(x)==was.s);if(same)same.focus();else if(!f&&n.length)(n[was.i]||n[n.length-1]).focus()}}
const wrap=h=>$(`<div>${h}</div>`);
const hubTabs=on=>isWide()?'':`<div class="tabs">${[['large','Sessions'],['palette','Commands'],['keys','Keys']].concat(V=='B'?[['browsers','Browser']]:[]).map(([k,l])=>`<button class="${k==on?'on':''}" data-ov="${k}">${l}</button>`).join('')}<button class="x" data-act="ov.close" title="Close">${ic('dismiss',16)}</button></div>`;   // owner, 2026-12-17: the phone's sheet has a close button too, at the right of its tabs
function listOv(html,items,rowHtml,onPick,onMove,group){
  const e=wrap(html),q=e.querySelector('.q'),list=e.querySelector('.list');let idx=0,shown=[];
  // group: a heading over each run of rows; a heading with no row left under it is not shown (owner, 2026-12-18)
  const fill=()=>{const w=q.value.toLowerCase();shown=items().filter(x=>x.text.toLowerCase().includes(w));idx=Math.min(idx,Math.max(0,shown.length-1));
    let prev=null;list.innerHTML=shown.map((x,i)=>{let h='';if(group){const g=group(x);if(g!==prev){h=`<div class="gh">${esc(g)}</div>`;prev=g}}
      return h+rowHtml(x,i==idx&&isWide(),i)}).join('')||(group?'<div class="pad dim">No command matches</div>':'');const h=list.querySelector('.hi');if(h)h.scrollIntoView({block:'nearest'});if(onMove&&shown[idx])onMove(shown[idx],e)};
  q.oninput=()=>{idx=0;fill()};
  list.onclick=ev=>{const r=ev.target.closest('[data-i]');if(r)onPick(shown[+r.dataset.i],ev)};
  st.ovKey=(ev,k)=>{if(k=='Down'){idx=Math.min(shown.length-1,idx+1);fill();return true}if(k=='Up'){idx=Math.max(0,idx-1);fill();return true}
    if(k=='Enter'){if(shown[idx])onPick(shown[idx],ev);return true}return false};
  // owner, 2026-12-17: on a wide screen the mouse wheel over the list moves the highlight, one row for each notch; the list
  // scrolls only to keep the highlighted row in sight. A touchpad's small movements add up to a row.
  {let acc=0,t=0;list.addEventListener('wheel',ev=>{if(!isWide()||ev.ctrlKey)return;ev.preventDefault();
    const now=ev.timeStamp;if(now-t>250)acc=0;t=now;acc+=ev.deltaMode?ev.deltaY*40:ev.deltaY;if(Math.abs(acc)<40)return;
    const d=acc>0?1:-1;acc=0;const n=Math.max(0,Math.min(shown.length-1,idx+d));if(n!=idx){idx=n;fill()}},{passive:false})}
  setTimeout(fill);return e}
// The links slot (owner, 2026-12-16; this departs from the terminal monitor's slot as built, which is to change the same way).
// The first mark is this machine, then one mark per relay in the links dialog's order. Exactly one mark is filled: where the
// selected session comes from. The name after the marks is that relay's; for a session of this machine it says local.
// A relay whose link is down has its mark in the Link lost colour. The phone's strip has the same marks without the name.
const linksMarks=()=>{const m=cur()&&cur().machine,d=downRelays();return `<span title="This machine">${m?'○':'●'}</span>`+RELAYS.map(r=>`<span class="${d.includes(r)?'dn':''}" title="${esc(r.name)}: ${esc(r.state)}">${r.name==m?'●':'○'}</span>`).join('')};
const linksSlot=()=>{const m=cur()&&cur().machine;return RELAYS.length?`${linksMarks()} ${m?`<bdi>${esc(m)}</bdi>`:'local'}`:''};
// owner, 2026-12-18: a relay command chosen in the palette while the links dialog is closed opens the dialog. Pair goes on
// to its form; the others need a relay chosen, so the focus waits on that command's button while Up and Down choose one.
const LINKS_FIRST='Open the links dialog first',LACT={'links.edit':'link.edit','links.disconnect':'link.disc','links.reconnect':'link.reco','links.forget':'link.forget'};
function viaLinks(id){openOv('links');if(id=='links.pair'){run(id);render();return}const b=ovEl&&ovEl.querySelector(`.btns [data-act="${LACT[id]}"]`);if(b)b.focus();render()}
// the key bindings' groups, as the TUI's
const KGROUPS=['Monitor','Sessions','Session','Screen','Links','Links dialog'];
const KGROUP=id=>['palette','mode.direct','mode.prefixed','keys.list','exit'].includes(id)?'Monitor':id.startsWith('sessions.')||id=='attention.jump'?'Sessions':
  id.startsWith('session.')||id=='clipboard.copy'?'Session':id=='links.open'?'Links':id.startsWith('links.')?'Links dialog':'Screen';
const BUILD={
 palette(){return listOv(`${hubTabs('palette')}<input class="q" data-focus placeholder="Type a command" autocomplete="off" spellcheck="false"><div class="list"></div>`,
   ()=>CMDS.map(c=>({id:c[0],text:c[1]})),
   (x,hi,i)=>`<div class="it ${hi?'hi':''} ${unavailable(x.id)&&unavailable(x.id)!=LINKS_FIRST?'un':''}" data-i="${i}"><span>${esc(x.text)}${x.id=='bell.toggle'?` (${st.bell?'on':'off'})`:''}</span><span class="kk">${esc(unavailable(x.id)==LINKS_FIRST?keysFor(x.id):unavailable(x.id)||keysFor(x.id))}</span></div>`,
   x=>{if(unavailable(x.id)==LINKS_FIRST)return viaLinks(x.id);if(unavailable(x.id))return;if(!x.id.startsWith('links.')||x.id=='links.open')closeOv(true);run(x.id);render()})},
 large(){const w=isWide();
   return listOv(`${hubTabs('large')}${w?'<h3>Sessions <span class="stale">as of '+st.asof+'</span><button class="x" data-act="ov.close" title="Close">'+ic('dismiss',16)+'</button></h3>':''}<input class="q" data-focus placeholder="Search sessions" autocomplete="off" spellcheck="false"><div class="split"><div class="list"></div>${w?'<div class="pane"></div>':''}</div>${RELAYS.length&&!w?`<div class="foot" data-run="links.open">links ${linksSlot()}</div>`:''}`,
   ()=>S.map((s,i)=>({i,s,text:s.status+' '+labelText(s)})),
   (x,hi,i)=>`<div class="it ${hi?'hi':''}" data-i="${i}" style="--rc:${x.s.colour?colVar(x.s.colour):'var(--fg)'};border-left:3px solid ${x.i==st.sel?colVar(x.s.colour||'magenta'):'transparent'}">${w?`<span class="cn">${x.s.name?`<bdi style="color:${labVar(x.s.colour)}">${esc(x.s.name)}</bdi>`:''}</span><span class="ct"><bdi>${esc(x.s.title)}</bdi></span><span class="cm">${badge(x.s.machine)}</span><span class="cs">${stl(x.s)}</span>`:`<span class="sl" style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${stl(x.s)} &nbsp;${labelHtml(x.s)}</span><button class="kk" data-more style="padding:4px 10px">${ic('more',20)}</button>`}</div>`,
   (x,ev)=>{if(ev.target&&ev.target.dataset&&'more' in ev.target.dataset){closeOv(true);return openAnn(x.i)}switchTo(x.i)},
   (x,e)=>{const p=e.querySelector('.pane');if(p)p.innerHTML=`<b style="color:${labVar(x.s.colour)}">${x.s.name?esc(x.s.name):'<i>Unnamed</i>'}</b>\n\n${x.s.note?esc(x.s.note):'<i>No note</i>'}`})},
 // owner, 2026-12-18: Key bindings searches as the palette does, and its commands sit under the TUI's group headings
 keys(){return listOv(`${hubTabs('keys')}<h3>Key bindings<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="mline" style="color:inherit">${st.touch?'View only on a touch device.':'Browser keys · prefix '+PFXSHOW+'. (Changing a key is in the #916 prototype.)'}</div><input class="q" data-focus placeholder="Type to search commands" autocomplete="off" spellcheck="false"><div class="list"></div>`,
   ()=>CMDS.filter(c=>!c[0].startsWith('web.')).map((c,n)=>({id:c[0],text:c[1],g:KGROUP(c[0]),n})).sort((a,b)=>KGROUPS.indexOf(a.g)-KGROUPS.indexOf(b.g)||a.n-b.n),
   (x,hi,i)=>`<div class="it ${hi?'hi':''}" data-i="${i}"><span>${esc(x.text)}</span><span class="kk">${esc(keysFor(x.id)||'—')}</span></div>`,
   ()=>{},null,x=>x.g)},
 ann(o){const s=S[o.i];return wrap(`<h3><span class="dim">annotations</span> <span style="color:${labVar(s.colour)};overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${labelHtml(s)}</span><button class="x" data-act="ov.close" title="Close">${ic('dismiss',16)}</button></h3>${annForm(o.i)}`)},
 composer(o){const e=wrap(`<h3>Compose<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><textarea class="fill" data-focus="always" data-f="text" placeholder="Text to insert, without a trailing Enter" autocomplete="off" spellcheck="false">${esc(st.draft||'')}</textarea>
   ${lost()?'<div class="mline">Not connected. The text is kept; Insert works again once connected.</div>':''}
   <div class="btns"><button class="btn" disabled>${ic('back',16)} Back</button><button class="btn" disabled>Forward ${ic('forward',16)}</button><span class="sp"></span><button class="btn" data-act="comp.cancel">Cancel</button><button class="btn pri needs-conn" data-act="comp.insert">Insert</button></div>`);
   e.querySelector('textarea').oninput=ev=>{st.draft=ev.target.value};return e},
 copybox(){const b=term.buffer.active,lines=[];for(let i=0;i<b.length;i++)lines.push(b.getLine(i).translateToString(true));
   const text=lines.join('\n').trimEnd(),L=text.split('\n');
   const e=wrap(`<h3>Select and copy<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3>${cur().cut?'<div class="mline" style="color:inherit">Older history is not shown.</div>':''}<textarea class="fill" readonly></textarea><div class="grid" style="display:none"><div class="gi"><div class="sel" style="display:none"></div></div></div><div class="btns"><label class="dim"><input type="checkbox" checked> Strip decorations</label><label class="dim"><input type="checkbox" class="rectcb"> Rectangle selection</label><span class="dim rinfo"></span><span class="sp"></span><button class="btn pri" data-act="copy.copy">Copy</button></div>`);
   const ta=e.querySelector('textarea');ta.value=text;setTimeout(()=>ta.scrollTop=ta.scrollHeight);
   // Rectangle selection (owner, 2026-12-16): ticked, the selection is a rectangle of screen cells, not a run along the lines.
   // A mouse drags it corner to corner. A finger taps two opposite corners, so that dragging still scrolls.
   const grid=e.querySelector('.grid'),gi=e.querySelector('.gi'),sel=e.querySelector('.sel'),cb=e.querySelector('.rectcb'),info=e.querySelector('.rinfo');
   gi.append(...L.map(l=>{const d=document.createElement('div');d.className='r';d.textContent=l;return d}));
   let cw=8,lh=17,a=null,z=null,drag=false,pt='mouse',second=false;e._lines=L;
   const cell=ev=>{const r=gi.getBoundingClientRect();return{c:Math.max(0,Math.floor((ev.clientX-r.left)/cw)),r:Math.min(L.length-1,Math.max(0,Math.floor((ev.clientY-r.top)/lh)))}};
   const draw=()=>{e._rectOn=cb.checked;if(!cb.checked){info.textContent='';e._rect=null;return}
     if(!a){sel.style.display='none';e._rect=null;info.textContent=matchMedia('(pointer: coarse)').matches?'Tap two opposite corners':'Drag from corner to corner';return}
     const c0=Math.min(a.c,z.c),c1=Math.max(a.c,z.c),r0=Math.min(a.r,z.r),r1=Math.max(a.r,z.r);
     Object.assign(sel.style,{display:'',left:c0*cw+'px',top:r0*lh+'px',width:(c1-c0+1)*cw+'px',height:(r1-r0+1)*lh+'px'});
     e._rect={c0,c1,r0,r1};info.textContent=second?'Tap the opposite corner':`${r1-r0+1} ${r1>r0?'rows':'row'} × ${c1-c0+1} ${c1>c0?'columns':'column'}`};
   const toggle=()=>{const on=cb.checked;ta.style.display=on?'none':'';grid.style.display=on?'':'none';a=z=null;second=false;
     if(on){const p=document.createElement('span');p.textContent='M'.repeat(20);p.style.cssText='position:absolute;visibility:hidden;white-space:pre';gi.append(p);cw=p.getBoundingClientRect().width/20||cw;p.remove();lh=gi.querySelector('.r').getBoundingClientRect().height||lh;grid.scrollTop=grid.scrollHeight}
     draw()};
   cb.onchange=toggle;
   gi.onpointerdown=ev=>{pt=ev.pointerType;if(pt=='touch')return;ev.preventDefault();a=z=cell(ev);drag=true;gi.setPointerCapture(ev.pointerId);draw()};
   gi.onpointermove=ev=>{if(!drag)return;z=cell(ev);draw();const g=grid.getBoundingClientRect();if(ev.clientY>g.bottom-12)grid.scrollTop+=lh;if(ev.clientY<g.top+12)grid.scrollTop-=lh;if(ev.clientX>g.right-12)grid.scrollLeft+=cw;if(ev.clientX<g.left+12)grid.scrollLeft-=cw};
   gi.onpointerup=gi.onpointercancel=()=>{drag=false};
   gi.onclick=ev=>{if(pt!='touch')return;if(second){z=cell(ev);second=false}else{a=z=cell(ev);second=true}draw()};
   e._demo=()=>{cb.checked=true;toggle();const n=L.length;a={c:4,r:Math.max(0,n-5)};z={c:21,r:Math.max(0,n-3)};draw()};
   return e},
 links(o){return buildLinks(o)},
 browsers(o){return buildBrowsers(o)},
 notif(){return wrap(`<h3>Notifications<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="list">${notifRows()}</div>`)},
 pair(o){return buildPair(o)},
};
function confirmBox(title,html,yes,fn){closeConfirm();
  const b=$('<div id="back2"></div>'),c=$(`<div class="ov confirm" id="conf"><b>${esc(title)}</b><div>${html}</div><div class="btns" style="padding:0"><button class="btn" id="cno">Cancel</button><button class="btn danger" id="cyes">${esc(yes)}</button></div></div>`);
  b.onmousedown=e=>{e.preventDefault();closeConfirm()};app.append(b,c);el('cno').onclick=closeConfirm;el('cyes').onclick=()=>{closeConfirm();fn()};el('cno').focus()}
function closeConfirm(){['back2','conf'].forEach(i=>{const e=el(i);if(e)e.remove()})}

// ---------------------------------------------------------------- annotations: a drawer (wide), a sheet (phone)
function annForm(i){const s=S[i];
  // owner, 2026-12-17: the name and the colour are in one column and the note fills the rest; a caption is above each field,
  // with Revert at its right while the field has the focus; the message line takes room only while it has a message
  return `<div class="annf"><div class="acol">
     <div class="fld"><div class="cap"><label>Name</label><button class="rev" data-act="ann.revert" tabindex="-1">Revert</button></div><div class="f"><input data-ann="name" data-i="${i}" maxlength="64" value="${esc(s.name)}" autocomplete="off" autocapitalize="off" spellcheck="false"></div></div>
     <div class="fld"><div class="cap"><label>Colour</label><span>${cname(s.colour)}</span></div><div class="f swt">${COLOURS.map(c=>`<button data-act="ann.colour" data-c="${c}" data-i="${i}" tabindex="${c==s.colour?0:-1}" title="${cname(c)}" class="${c==s.colour?'on':''} ${c?'':'no'} ${c=='black'?'blk':''}" style="background:${c?`var(--${c})`:'transparent'}">${c?'':ic('none',16)}</button>`).join('')}</div></div></div>
     <div class="fld note"><div class="cap"><label>Note</label><button class="rev" data-act="ann.revert" tabindex="-1">Revert</button></div><div class="f"><textarea data-ann="note" data-i="${i}" autocomplete="off" spellcheck="false">${esc(st.annDraft&&st.annDraft.i==i&&st.annDraft.note!=null?st.annDraft.note:s.note)}</textarea></div><div class="mline">${esc(st.annMsg)}</div></div></div>`}
function openAnn(i,field){st.annMsg='';st.annAuto=false;if(isWide()){st.ann={i};drawDrawer();render();
  const f=field=='colour'?drawer.querySelector('.swt .on')||drawer.querySelector('.swt button'):field=='note'?drawer.querySelector('textarea'):drawer.querySelector('input');if(f)f.focus()}else openOv('ann',{i})}
function drawDrawer(){if(!st.ann){drawer.className='';drawer.innerHTML='';return}const s=S[st.ann.i];drawer.className='open';drawer.style.setProperty('--sc',colVar(s.colour));
  drawer.innerHTML=`<div class="grip" title="Drag to change the height"></div><div class="annh"><span class="dim">annotations</span><span style="color:${labVar(s.colour)};font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${labelHtml(s)}</span><button class="x" data-act="ann.close" title="Close (Esc)">${ic('dismiss',16)}</button></div>${annForm(st.ann.i)}`}
function closeDrawer(){st.ann=null;st.annAuto=false;drawDrawer();render()}
app.addEventListener('focusout',e=>{const t=e.target;if(!t.dataset||!t.dataset.ann)return;const s=S[+t.dataset.i],k=t.dataset.ann;if(!s||t.value==s[k])return;
  if(lost()){st.annDraft={i:+t.dataset.i,[k]:t.value};st.annMsg=(k=='name'?'Name':'Note')+': Not saved'}else{s[k]=t.value;st.annMsg='';st.annDraft=null}
  const m=(t.closest('#drawer')||ovEl||app).querySelector('.mline');if(m)m.textContent=st.annMsg;render()});
drawer.addEventListener('mousedown',e=>{if(!e.target.classList.contains('grip'))return;e.preventDefault();
  const mv=ev=>{const r=el('col').getBoundingClientRect();drawer.style.height=Math.max(170,Math.min(r.height/2,r.bottom-ev.clientY-(keyrow.offsetHeight||0)))+'px'};
  const up=()=>{removeEventListener('mousemove',mv);removeEventListener('mouseup',up);render()};addEventListener('mousemove',mv);addEventListener('mouseup',up)});

// ---------------------------------------------------------------- links dialog
function buildLinks(o){o.hi=Math.min(o.hi||0,Math.max(0,RELAYS.length-1));const r=RELAYS[o.hi],w=isWide(),f=o.f;
  const head=`<h3>links<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3>`,msg=o.msg?`<div class="mline">${esc(o.msg)}</div>`:'';
  if(o.form=='pair'){o.lock=true;return wrap(`${head}<div class="form">
     ${o.again?`<span class="dim">Relay</span><b><bdi>${esc(r.name)}</bdi></b>`:`<label>Address</label><input data-f="addr" data-focus value="${esc(f.addr||'')}" placeholder="host:port" autocomplete="off" autocapitalize="off" spellcheck="false">`}
     <label>PIN</label><input class="pin" data-f="pin" ${o.again?'data-focus':''} value="${esc(f.pin||'')}" inputmode="numeric" maxlength="10" placeholder="8 digits" autocomplete="off" data-1p-ignore data-lpignore="true" spellcheck="false">
     <div class="note">The PIN travels over the transport you reach this page through, so its provider can see it. To keep it from them, pair from a terminal on the serving machine.</div></div>${msg}
     <div class="btns"><button class="btn" data-act="link.back">Cancel</button><button class="btn pri" data-act="link.submit">Pair</button></div>`)}
  if(o.form=='wait'){o.lock=true;return wrap(`${head}<div class="wait"><span class="spin"></span>Pairing with <bdi>${esc(f.addr||r.addr)}</bdi>…</div>`)}
  if(o.form=='name'){o.lock=true;return wrap(`${head}<div class="form"><span class="dim">Paired</span><div>Compare this fingerprint with the relay's screen: <code>${esc(r.fp)}</code></div>
     <label>Name</label><input data-f="name" data-focus value="${esc(f.name??r.name)}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>${msg}<div class="btns"><button class="btn pri" data-act="link.keep">Keep name</button></div>`)}
  if(o.form=='edit'){o.lock=true;return wrap(`${head}<div class="form"><label>Name</label><input data-f="name" data-focus value="${esc(f.name??r.name)}" autocomplete="off" autocapitalize="off" spellcheck="false"><label>Address</label><input data-f="addr" value="${esc(f.addr??r.addr)}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>${msg}
     <div class="btns"><button class="btn" data-act="link.back">Cancel</button><button class="btn pri" data-act="link.save">Save</button></div>`)}
  if(!RELAYS.length)return wrap(`${head}<div class="pad">A relay is a program on another machine that offers that machine's sessions to this monitor. Run <code>c2 relay</code> on the other machine and press <code>p</code> there to get a PIN.</div><div class="btns"><button class="btn pri" data-act="link.pair">Pair a relay</button></div>`);
  const dis=r.state=='Disconnected',detail=x=>`Fingerprint <code>${esc(x.fp)}</code> · paired ${x.paired}${x.state!='Linked'?` · <bdi>${esc(x.reason||'')}</bdi>; ${esc(x.next||'')}`:''}`;
  const cmds=(x,keys)=>`<button class="btn" data-act="link.edit">${keys?'<kbd>E</kbd>':''}Edit</button>${x.state=='Disconnected'?`<button class="btn" data-act="link.reco">${keys?'<kbd>R</kbd>':''}Reconnect</button>`:`<button class="btn" data-act="link.disc">${keys?'<kbd>D</kbd>':''}Disconnect</button>`}<button class="btn danger" data-act="link.forget">${keys?'<kbd>Del</kbd>':''}Forget</button>`;
  st.ovKey=(e,k,inField)=>{if(inField)return false;const n=RELAYS.length;
    if(k=='Down'){o.hi=Math.min(n-1,o.hi+1);drawOv();return true}if(k=='Up'){o.hi=Math.max(0,o.hi-1);drawOv();return true}
    const a={p:'link.pair',e:'link.edit',d:dis?'':'link.disc',r:dis?'link.reco':'',Del:'link.forget'}[k.length==1?k.toLowerCase():k];if(a){act(a);return true}return false};
  if(w)return wrap(`${head}<div class="list"><table class="tbl"><thead><tr><th>NAME</th><th>STATE</th><th>VERSION</th><th>ADDRESS</th><th>LAST LINKED</th></tr></thead><tbody>
     ${RELAYS.map((x,i)=>`<tr class="${i==o.hi?'hi':''}" data-act="link.hi" data-i="${i}"><td><bdi>${esc(x.name)}</bdi></td><td class="keep"><span class="st-${x.state.split(' ')[0]}">${esc(x.state)}</span></td><td><bdi>${esc(x.version)}</bdi></td><td><bdi>${esc(x.addr)}</bdi></td><td>${x.last}</td></tr>`).join('')}</tbody></table></div>
     <div class="detail">${detail(r)}</div>${msg}<div class="btns left"><button class="btn" data-act="link.pair"><kbd>P</kbd>Pair</button>${cmds(r,true)}</div>`);
  return wrap(`${head}<div class="list">${RELAYS.map((x,i)=>`<div class="card"><div class="ch" data-act="link.open" data-i="${i}"><b><bdi>${esc(x.name)}</bdi></b><span class="sp"></span><span class="st-${x.state.split(' ')[0]}">${x.state=='Linked'?'● ':'○ '}${esc(x.state)}</span></div>
     ${o.open==i?`<div class="cb"><div class="kv"><span>Version</span><bdi>${esc(x.version)}</bdi><span>Address</span><bdi>${esc(x.addr)}</bdi><span>Last linked</span><span>${x.last}</span><span>Fingerprint</span><code>${esc(x.fp)}</code><span>Paired</span><span>${x.paired}</span>${x.state!='Linked'?`<span>Why</span><bdi>${esc(x.reason||'')}</bdi><span>Next</span><span>${esc(x.next||'')}</span>`:''}</div><div class="btns left">${cmds(x,false)}</div></div>`:''}</div>`).join('')}</div>${msg}
     <div class="btns"><button class="btn pri" data-act="link.pair" style="flex:1">Pair a relay</button></div>`)}

// ---------------------------------------------------------------- notifications and paired browsers
const me=()=>BROWSERS.find(b=>b.me);
function notifRows(){const n=st.nf;
  if(n.scene=='iphone')return `<div class="nmsg">On an iPhone, notifications need climon2 on the Home Screen. In Safari tap Share, then Add to Home Screen, open climon2 from there and pair it.</div>`;
  if(n.scene=='featureoff')return `<div class="nmsg">Notifications are turned off on the serving machine.</div>`;
  return `<div class="swrow"><div><b>Notifications</b><div class="sub">When a session needs attention or finishes, and when a browser is paired, while climon2 is not in front.</div></div><button class="sw2 ${n.on?'on':''} needs-conn" role="switch" aria-checked="${n.on}" data-act="nf.toggle"></button></div>
   ${n.msg?`<div class="nmsg">${esc(n.msg)}</div>`:''}
   <div class="swrow ${n.on?'':'dis'}"><div><b>Hide session names in notifications</b><div class="sub">A notification then says only that a session needs attention or has finished.</div></div><button class="sw2 ${n.hide?'on':''} needs-conn" role="switch" aria-checked="${n.hide}" data-act="nf.hide"></button></div>
   ${n.on?`<div class="sub" style="padding:0 14px">A notification will look like this:</div><div class="nprev"><img src="icons/icon-${ICON}-192.png" alt=""><div><b>${n.hide?'climon2':'laptop: web • npm run dev'}</b>${n.hide?'A session needs attention':'Needs attention'}</div></div>`:''}`}
const nTag=b=>b.notif=='on'?'<span class="tag ok">notifications on</span>':b.notif=='broken'?'<span class="tag bad">notifications not working</span>':'';
const connTxt=b=>b.views?`${b.views} web view${b.views>1?'s':''} open since ${b.since}`:`Last used ${b.lastUsed}`;
function meCard(withNotif){const b=me();return `<div class="card"><div class="ch" style="cursor:default"><b><bdi>${esc(b.name)}</bdi></b><span class="tag">this browser</span><code class="dim">${b.id}</code></div>
   <div class="cb"><div class="kv"><span>Connected</span><span>${connTxt(b)}</span><span>Paired</span><span>${b.paired}</span><span>Address</span><bdi>${esc(b.addr)}</bdi></div></div>
   ${withNotif?notifRows():''}<div class="btns left"><button class="btn needs-conn" data-act="br.rename" data-id="${b.id}">Rename</button><button class="btn needs-conn" data-act="pk.add">Add a passkey</button><span class="sp"></span><button class="btn danger" data-act="br.forget">Forget this browser</button></div></div>`}
function brActs(b){return `<button class="btn needs-conn" data-act="br.rename" data-id="${b.id}">Rename</button>${b.notif!='off'?`<button class="btn needs-conn" data-act="br.nfoff" data-id="${b.id}">Turn notifications off</button>`:''}<button class="btn danger needs-conn" data-act="${b.me?'br.forget':'br.revoke'}" data-id="${b.id}">${b.me?'Forget this browser':'Revoke'}</button>`}
function brTable(o,list){o.hi=Math.min(o.hi||0,list.length-1);const h=list[o.hi];
  return `<table class="tbl"><thead><tr><th>NAME</th><th>ID</th><th>CONNECTED</th><th>PAIRED</th><th>NOTIFICATIONS</th></tr></thead><tbody>${list.map((b,i)=>`<tr class="${i==o.hi?'hi':''}" data-act="br.hi" data-i="${i}"><td><bdi>${esc(b.name)}</bdi>${b.me?' <span class="tag">this browser</span>':''}</td><td><code>${b.id}</code></td><td>${connTxt(b)}</td><td>${b.paired}</td><td class="keep">${b.notif=='on'?'on':b.notif=='broken'?'<span class="st-Failed">not working</span>':'—'}</td></tr>`).join('')}</tbody></table>
   ${h?`<div class="detail">Reached at <bdi>${esc(h.addr)}</bdi></div><div class="btns left">${brActs(h)}</div>`:''}`}
function brCards(o,list){return list.map(b=>`<div class="card"><div class="ch" data-act="br.open" data-id="${b.id}"><b><bdi>${esc(b.name)}</bdi></b>${b.me?'<span class="tag">this browser</span>':''}${nTag(b)}<span class="sp"></span><span class="dim">${b.views?'● connected':'○'}</span></div>
   ${o.open==b.id?`<div class="cb"><div class="kv"><span>ID</span><code>${b.id}</code><span>Connected</span><span>${connTxt(b)}</span><span>Paired</span><span>${b.paired}</span><span>Address</span><bdi>${esc(b.addr)}</bdi></div><div class="btns left">${brActs(b)}</div></div>`:''}</div>`).join('')}
const pkRows=()=>PASSKEYS.map((p,i)=>`<div class="it" style="cursor:default"><span><bdi>${esc(p.name)}</bdi> <span class="dim">added ${p.added} · last used ${p.used}</span></span><button class="btn danger needs-conn" data-act="pk.remove" data-i="${i}">Remove</button></div>`).join('')||'<div class="pad dim">No passkeys. A passkey lets a browser that lost its pairing pair again without a code.</div>';
const pairBtn=`<div class="btns"><button class="btn pri needs-conn" data-act="pair.start" style="${'flex:0 1 auto'}">Pair a browser</button></div>`;
function openBrowsers(sec){openOv('browsers',{sec:sec||'this',cls:SET&&isWide()?'side-right':''})}
function buildBrowsers(o){const w=isWide(),others=BROWSERS.filter(b=>!b.me),stale=`<span class="stale">as of ${st.asof}</span>`;
  if(V=='A')return wrap(`<h3>Browsers ${stale}<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="list"><div class="sect">This browser</div>${meCard(true)}
     <div class="sect">Other paired browsers</div>${w?brTable(o,others):brCards(o,others)}<div class="sect">Passkeys</div>${pkRows()}</div>${pairBtn}`);
  if(SET){const secs=[['this','This browser'],['notif','Notifications'],['keyrow','Key row'],['browsers','Paired browsers'],['passkeys','Passkeys']];
    const body={this:()=>meCard(false),notif:()=>notifRows(),keyrow:()=>keyEd(),browsers:()=>brCards(o,others)+pairBtn,passkeys:()=>pkRows()+`<div class="btns left"><button class="btn needs-conn" data-act="pk.add">Add a passkey</button></div>`};
    if(w)return wrap(`<h3>Settings ${stale}<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="tabs">${secs.map(([k,l])=>`<button class="${k==o.sec?'on':''}" ${k==o.sec?'data-focus':''} data-act="br.sec" data-k="${k}">${l}</button>`).join('')}</div><div class="list">${body[o.sec]()}</div>`);
    // owner, 2026-12-17: on a phone the sheet shows one tab at a time, so it is clear where one ends; the strip of tabs scrolls sideways as the key row does
    if(V!='B'){if(!body[o.sec])o.sec='this';return wrap(`<h3>Settings ${stale}<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="tabs scroll">${secs.map(([k,l])=>`<button class="${k==o.sec?'on':''}" data-act="br.sec" data-k="${k}">${l}</button>`).join('')}</div><div class="list">${body[o.sec]()}</div>`)}
    return wrap(`${V=='B'?hubTabs('browsers'):`<h3>Settings ${stale}<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3>`}<div class="list">${secs.map(([k,l])=>`<div class="sect">${l}</div>${body[k]()}`).join('')}</div>`)}
  return wrap(`<h3>Paired browsers ${stale}<button class="x" data-act="ov.close">${ic('dismiss',16)}</button></h3><div class="list">${w?brTable(o,BROWSERS):brCards(o,BROWSERS)}<div class="sect">Passkeys</div>${pkRows()}</div>${pairBtn}`)}
function buildPair(o){o.lock=true;o.step=o.step||'code';o.left=o.left??120;o.addr=o.addr||0;
  if(o.step=='code')return wrap(`<h3>Pair a browser<button class="x" data-act="pair.cancel" title="Cancel pairing">${ic('dismiss',16)}</button></h3><div class="pairbox"><div class="qr"><img src="qr.svg" alt="QR code holding the address and the code"></div><div style="flex:1;min-width:200px">
     <div class="sub">At</div><select data-act-change="pair.addr">${ADDRS.map((a,i)=>`<option ${i==o.addr?'selected':''}>${esc(a)}</option>`).join('')}</select>
     <div class="code">K7M4 PX9Q</div><div class="sub">Open that address in the other browser and type this code, or scan the QR code with its camera. It works once, for <span id="pleft">${fmt(o.left)}</span>.</div></div></div>
     <div class="btns"><button class="protohint" data-act="pair.entered">prototype: the other browser enters the code</button><span class="sp"></span><button class="btn" data-act="pair.cancel">Cancel pairing</button></div>`);
  return wrap(`<h3>Pair a browser<button class="x" data-act="pair.cancel" title="Cancel pairing">${ic('dismiss',16)}</button></h3><div class="pad" style="text-align:center"><div>A browser entered the code. It shows a check number.</div><div class="num">482 915</div><div class="sub">Approve only if the other browser shows the same number.</div></div>
     <div class="form"><label>Name</label><input data-f="name" value="${esc(o.f.name??'Safari on iPhone')}" autocomplete="off" spellcheck="false"></div>
     <div class="btns"><button class="btn" data-focus data-act="pair.cancel">Cancel</button><button class="btn pri" data-act="pair.approve">Approve</button></div>`)}
const fmt=s=>Math.floor(s/60)+':'+String(s%60).padStart(2,'0');

// ---------------------------------------------------------------- actions
const ACT={
 'ov.close':()=>closeOv(),
 'ov.esc':()=>{const o=st.ov&&st.ov.opt;if(!o)return;if(st.ov.kind=='links'&&o.form&&o.form!='wait'){if(o.form=='name')return act('link.keep');o.form=null;o.msg='';return drawOv()}
   if(st.ov.kind=='links'&&o.form=='wait')return;if(st.ov.kind=='pair')return;closeOv()},
 'ann.close':()=>closeDrawer(),
 'ann.colour':d=>{if(lost()){st.annMsg='Not connected: a colour cannot be chosen';}else{S[+d.i].colour=d.c;st.annMsg=''}if(st.ann)drawDrawer();else drawOv();render()},
 'ann.revert':(d,b)=>{const f=b.closest('.fld').querySelector('input,textarea');f.value=S[+f.dataset.i][f.dataset.ann];st.annDraft=null;st.annMsg='';f.focus()},
 'comp.cancel':()=>closeOv(),
 'comp.insert':()=>{const v=st.draft||'';st.draft='';closeOv();if(v)sendBytes(v.replace(/\n/g,'\r'))},
 'copy.rect':()=>ovEl&&ovEl._demo&&ovEl._demo(),
 'copy.copy':()=>{const ta=ovEl.querySelector('textarea'),R=ovEl._rect,t=ovEl._rectOn&&R?ovEl._lines.slice(R.r0,R.r1+1).map(l=>l.slice(R.c0,R.c1+1).trimEnd()).join('\n'):ta.value.slice(ta.selectionStart,ta.selectionEnd)||ta.value;navigator.clipboard&&navigator.clipboard.writeText(t).catch(()=>{});closeOv();toast({html:`Copied ${t.length} characters`})},
 // links
 'link.hi':d=>{st.ov.opt.hi=+d.i;drawOv()},
 'link.open':d=>{const o=st.ov.opt;o.open=o.open==+d.i?-1:+d.i;o.hi=+d.i;drawOv()},
 'link.pair':()=>{const o=st.ov.opt;o.form='pair';o.again=false;o.f={};o.msg='';drawOv()},
 'link.back':()=>{const o=st.ov.opt;o.form=null;o.msg='';o.f={};drawOv()},
 'link.submit':()=>{const o=st.ov.opt,pin=(o.f.pin||'').replace(/[\s-]/g,'');if(!o.again&&!o.f.addr){o.msg='An address is needed';return drawOv()}if(!/^\d{8}$/.test(pin)){o.msg='A PIN is 8 digits';return drawOv()}
   o.form='wait';o.msg='';drawOv();setTimeout(()=>{if(!st.ov||st.ov.opt!=o)return;RELAYS.push({name:'mini',state:'Linked',version:'0.9.1',addr:o.f.addr,last:'2026-12-16',fp:'7be4 02c9 d1a6 38f0',paired:'2026-12-16'});o.hi=RELAYS.length-1;o.f={};o.form='name';drawOv()},1600)},
 'link.keep':()=>{const o=st.ov.opt,n=(o.f.name||'').trim();if(n&&RELAYS.some((r,i)=>r.name==n&&i!=o.hi)){o.msg='Another relay has that name';return drawOv()}if(n)RELAYS[o.hi].name=n;o.form=null;o.f={};o.msg='';drawOv()},
 'link.edit':()=>{const o=st.ov.opt;o.form='edit';o.f={};o.msg='';drawOv()},
 'link.save':()=>{const o=st.ov.opt,r=RELAYS[o.hi];if(o.f.name!=null&&o.f.name.trim())r.name=o.f.name.trim();if(o.f.addr!=null&&o.f.addr.trim())r.addr=o.f.addr.trim();o.form=null;o.f={};drawOv()},
 'link.disc':()=>{const r=RELAYS[st.ov.opt.hi];r.state='Disconnected';r.reason='disconnected here';r.next='Reconnect dials it again';drawOv()},
 'link.reco':()=>{const o=st.ov.opt,r=RELAYS[o.hi];r.state='Dialling';r.reason='dialling';r.next='';drawOv();setTimeout(()=>{r.state='Linked';if(st.ov&&st.ov.opt==o)drawOv();else render()},1200)},
 'link.forget':()=>{const o=st.ov.opt,r=RELAYS[o.hi];confirmBox(`Forget ${r.name}?`,'Its link closes now if one is up, its sessions leave the list, and linking with it again needs a new PIN.','Forget',()=>{RELAYS.splice(o.hi,1);for(let i=S.length-1;i>=0;i--)if(S[i].machine==r.name){S.splice(i,1)}st.sel=Math.min(st.sel,S.length-1);drawOv();show()})},
 // notifications
 'nf.toggle':()=>{const n=st.nf;n.msg='';if(n.on){n.on=false;me().notif='off';return redraw()}
   if(n.scene=='blocked'){n.msg="This browser is blocking notifications from this address. Allow them in the browser's settings for this site, then turn them on here.";return redraw()}
   fakePrompt()},
 'nf.hide':()=>{st.nf.hide=!st.nf.hide;redraw()},
 'nf.allow':()=>{el('fakeprompt').remove();const n=st.nf;if(n.scene=='unknown'){n.msg='Notifications cannot be turned on in this browser. Look at the serving machine.';return redraw()}
   n.on=true;me().notif='on';redraw();fakeNote('climon2','Notifications are on')},
 'nf.block':()=>{el('fakeprompt').remove();st.nf.msg="This browser is blocking notifications from this address. Allow them in the browser's settings for this site, then turn them on here.";redraw()},
 // paired browsers
 'br.hi':d=>{st.ov.opt.hi=+d.i;drawOv()},
 'br.open':d=>{const o=st.ov.opt;o.open=o.open==d.id?null:d.id;drawOv()},
 'br.sec':d=>{st.ov.opt.sec=d.k;drawOv()},
 'kr.tap':d=>{if(kdragged)return;const v=d.k;if(kpick==v)kpick=null;else if(kpick&&ROW.includes(v)){const to=ROW.indexOf(v);ROW=ROW.filter(x=>x!=kpick);ROW.splice(to,0,kpick);kpick=null}else kpick=v;drawKeyEd()},
 'kr.left':()=>{const i=ROW.indexOf(kpick);if(i>0){ROW.splice(i,1);ROW.splice(i-1,0,kpick)}drawKeyEd()},
 'kr.right':()=>{const i=ROW.indexOf(kpick);if(i>=0&&i<ROW.length-1){ROW.splice(i,1);ROW.splice(i+1,0,kpick)}drawKeyEd()},
 'kr.out':()=>{if(kpick&&!ROW_FIXED.includes(kpick))ROW=ROW.filter(x=>x!=kpick);kpick=null;drawKeyEd()},
 'kr.in':()=>{if(kpick&&!ROW.includes(kpick))ROW.push(kpick);drawKeyEd()},
 'kr.reset':()=>{ROW=[...ROW_DEFAULT];kpick=null;drawKeyEd()},
 'br.rename':d=>{const b=BROWSERS.find(x=>x.id==d.id);b.name=b.name.endsWith(' (renamed)')?b.name.slice(0,-10):b.name+' (renamed)';redraw()},
 'br.nfoff':d=>{BROWSERS.find(x=>x.id==d.id).notif='off';redraw()},
 'br.revoke':d=>{const b=BROWSERS.find(x=>x.id==d.id);confirmBox(`Revoke ${b.name}?`,'It is disconnected at once. To use climon2 there again it must be paired again.','Revoke',()=>{BROWSERS.splice(BROWSERS.indexOf(b),1);redraw();toast({kind:'announce',html:`Revoked: <bdi>${esc(b.name)}</bdi> <code>${b.id}</code>, by <bdi>${esc(me().name)}</bdi>`})})},
 'br.forget':()=>confirmBox('Forget this browser?',"This browser is disconnected and its key is deleted. To use climon2 here again, pair it again.",'Forget',()=>go({state:'pair'})),
 'pk.add':()=>{if(lost())return;PASSKEYS.push({name:'Passkey '+(PASSKEYS.length+1),added:'2026-12-16',used:'never'});redraw();toast({kind:'announce',html:`Passkey added by <bdi>${esc(me().name)}</bdi> <code>${me().id}</code>`})},
 'pk.remove':d=>{PASSKEYS.splice(+d.i,1);redraw()},
 'pair.start':()=>openOv('pair'),
 'pair.cancel':()=>{closeOv();toast({html:'Pairing cancelled'})},
 'pair.entered':()=>{st.ov.opt.step='check';drawOv()},
 'pair.approve':()=>{const n=(st.ov.opt.f.name??'Safari on iPhone').trim()||'Safari on iPhone';BROWSERS.push({id:'c41d9e77',name:n,paired:'2026-12-16',views:1,since:clock().slice(0,5),addr:ADDRS[st.ov.opt.addr],notif:'off'});closeOv(true);
   toast({kind:'announce',html:`Paired: <bdi>${esc(n)}</bdi> <code>c41d9e77</code> at <bdi>${esc(ADDRS[0].replace('https://',''))}</bdi>, by code`});if(V!='C')openBrowsers(SET?'browsers':'');else render()},
 // the bar
 'bar.retry':()=>{st.trying=true;st.nextIn=1;st.attempt=0;renderBar();setTimeout(()=>{st.trying=false;renderBar()},900)},
 'bar.reload':()=>{st.barNote='prototype: the page would reload now';renderBar();setTimeout(()=>{st.barNote='';renderBar()},2200)},
 'bar.reconnect':()=>setConn('ok'),
};
function act(name,d,b){if(!st.ov&&/^(link\.|copy\.|pair\.(entered|approve|cancel)|br\.(hi|open|sec)|kr\.)/.test(name))return;if(ACT[name])ACT[name](d||{},b)}
function redraw(){if(st.ov)drawOv();else render()}
document.addEventListener('click',e=>{const t=e.target;if(t.closest('#proto,#scen,#state'))return;
  const a=t.closest('[data-act]');if(a){e.stopPropagation();return act(a.dataset.act,a.dataset,a)}
  const r=t.closest('[data-run]');if(r)return run(r.dataset.run);
  const o=t.closest('[data-ov]');if(o)return o.dataset.ov=='browsers'?openBrowsers():openOv(o.dataset.ov);
  const s=t.closest('[data-sel]');if(s)return switchTo(+s.dataset.sel)});
document.addEventListener('mousedown',e=>{if(e.target.closest('.rev,.k'))e.preventDefault()});
document.addEventListener('input',e=>{const t=e.target;if(t.dataset&&t.dataset.f&&st.ov)st.ov.opt.f[t.dataset.f]=t.value});
document.addEventListener('change',e=>{if(e.target.dataset&&e.target.dataset.actChange=='pair.addr')st.ov.opt.addr=e.target.selectedIndex});
function fakePrompt(){const p=$(`<div id="fakeprompt" style="position:fixed;left:${isWide()?90:10}px;top:8px;z-index:98;background:#f2f2f5;color:#111;border-radius:10px;padding:12px 14px;box-shadow:0 6px 30px #000c;width:300px;outline:2px dashed #ffd400;outline-offset:3px;font-size:13px"><div style="font-size:11px;color:#806a00">prototype: a fake of the browser's own prompt</div><b>k3x9q2-7280.euw.devtunnels.ms wants to</b><div style="margin:6px 0 10px">${ic('alert',16)} Show notifications</div><div style="display:flex;gap:8px;justify-content:flex-end"><button class="btn" style="border-color:#888" data-act="nf.block">Block</button><button class="btn" style="background:#1a73e8;color:#fff;border-color:#1a73e8" data-act="nf.allow">Allow</button></div></div>`);document.body.append(p)}
function fakeNote(t,b){const n=$(`<div style="position:fixed;right:${isWide()?100:8}px;top:8px;z-index:98;outline:2px dashed #ffd400;outline-offset:3px" class="nprev"><img src="icons/icon-${ICON}-192.png" alt=""><div><b>${esc(t)}</b>${esc(b)}</div></div>`);n.style.margin='0';document.body.append(n);setTimeout(()=>n.remove(),4500)}

// ---------------------------------------------------------------- toasts: one at a time, three seconds
const tq=[];let tShown=null;
function toast(t){tq.push(t);pump()}
function pump(){if(tShown||!tq.length)return;const t=tq.shift(),e=$(`<div class="toast ${t.kind||''}">${t.html}</div>`);tShown=e;
  const done=()=>{if(tShown!=e)return;e.remove();tShown=null;pump()};
  e.onclick=ev=>{ev.stopPropagation();done();if(t.s&&S.includes(t.s))switchTo(S.indexOf(t.s));else if(t.relay!=null){openOv('links',{hi:t.relay,open:t.relay})}};
  el('toasts').append(e);if(!Q.has('hold'))setTimeout(done,t.kind=='announce'?5000:3000)}

// ---------------------------------------------------------------- the lost-connection bar
const CONN={
 lost:{t:'Connection lost. Reconnecting...',b:['retry']},
 restarting:{t:'The web monitor is restarting',b:['retry']},
 stopped:{t:'The web monitor was stopped',b:['retry']},
 withdrawn:{t:'This address is no longer served',b:['retry']},
 displaced:{t:'Closed because too many web views were open',b:['reconnect'],stop:1},
 noroom:{t:'The web monitor has no room for another web view',b:['reconnect'],stop:1},
 violation:{t:'This web view stopped because something went wrong.',b:['reload'],stop:1},
 upgraded:{t:'climon2 was upgraded. Reload to continue.',b:['reload'],stop:1},
};
const BTN={retry:'Retry now',reload:'Reload',reconnect:'Reconnect'};
function setConn(kind){const was=st.conn,t=el('term');
  if(kind=='ok'){st.conn='ok';st.gone=false;t.style.cssText='';const p=ovEl&&ovEl.querySelector('.pin');if(p)p.value='';show();if(st.ov)drawOv();return}
  if(was=='ok'){st.asof=clock();const H=t.offsetHeight;t.style.height=H+'px';t.style.bottom='auto';t.style.top=`min(4px, calc(100% - ${H}px))`}      // the bar never resizes the session
  st.conn=kind=='lost30'||kind=='gone10'?'lost':kind;st.gone=kind=='gone10';st.lostFor=kind=='lost30'?31:kind=='gone10'?600:0;st.nextIn=kind=='lost'?1:8;st.attempt=kind=='lost'?0:3;
  if(st.ov&&st.ov.kind=='links'&&st.ov.opt.f)st.ov.opt.f.pin='';         // a typed PIN is cleared when the connection is lost
  render();if(st.ov)drawOv()}
function renderBar(){const c=CONN[st.conn];document.body.classList.toggle('lost',!!c);document.body.classList.toggle('stopk',!!(c&&c.stop));document.body.classList.toggle('gone10',st.gone);
  if(!c){bar.innerHTML='';document.body.style.setProperty('--barH','0px');return}
  const more=st.conn!='ok'&&!c.stop&&st.lostFor>=30,btns=more?['retry','reload']:c.b;
  const meta=st.barNote||(c.stop?'':V=='A'?(st.trying?'Trying…':`Next try in ${st.nextIn} s`):V=='C'?`lost ${fmt(st.lostFor)}`:V=='D'?`last update ${st.asof}${st.trying?' · Trying…':''}`:(st.trying?'Trying…':''));
  bar.className=c.stop?'stop':'';
  bar.innerHTML=`<span class="dotc"></span><div class="bt"><b>${esc(c.t)}</b></div><span class="meta">${esc(meta)}</span><span class="bb">${btns.map(b=>`<button data-act="bar.${b}">${BTN[b]}</button>`).join('')}</span>${more?'<div class="more">Still trying. If you reach the web monitor through a tunnel, reloading may ask you to sign in again.</div>':''}`;
  document.body.style.setProperty('--barH',bar.offsetHeight+'px');
  app.querySelector('.gone').innerHTML=`<b style="font-size:16px">Nothing to show</b><div style="max-width:380px">The connection has been lost for 10 minutes, so what was on screen has been cleared. It comes back when climon2 reconnects.</div>${st.draft?'<div class="dim">Your composer text is kept.</div><button class="btn" data-run="web.composer">Open the composer</button>':''}`}
function flashBar(){bar.classList.remove('flash');void bar.offsetWidth;bar.classList.add('flash')}
setInterval(()=>{const c=CONN[st.conn];if(c&&!c.stop){st.lostFor++;if(--st.nextIn<0){st.attempt++;st.nextIn=Math.min(30,2**st.attempt)}renderBar()}
  const o=st.ov&&st.ov.kind=='pair'&&st.ov.opt;if(o&&o.step=='code'&&o.left>0){o.left--;const p=el('pleft');if(p)p.textContent=fmt(o.left)}},1000);

// When the header folds its buttons onto a second row it grows; the side panel's heading and the headings of the panels docked
// to the top take the same height, so their lines stay on one pixel row.
// Nothing here may change the header's own size, or the observer would loop: it only copies the height, after the frame, when it changed.
{let last=0,q=0;new ResizeObserver(()=>{if(q)return;q=requestAnimationFrame(()=>{q=0;const h=top_.offsetHeight;if(h&&h!=last){last=h;document.documentElement.style.setProperty('--bandH',h+'px')}})}).observe(top_)}
// ---------------------------------------------------------------- render
// A side panel row in the manner of climon 1: two lines of plain text and the session's colour as an edge accent.
// Line 1 is the name, or the title of a session with no name, with the status at the right. Line 2 is the title of a named
// session, with the machine at the right. Every row has both lines, so every row is the same height.
const smallRows=()=>S.map((s,i)=>`<div class="row ${i==st.sel?'sel':''} ${s.colour?'col':''}" data-sel="${i}" tabindex="${i==st.sel?0:-1}" title="${esc(labelText(s))} — ${esc(s.status)}" style="--rc:${s.colour?colVar(s.colour):'transparent'}"><div class="r1"><span class="n1"><bdi>${esc(s.name||s.title)}</bdi></span>${stl(s)}</div><div class="r2"><span class="n2"><bdi>${s.name?esc(s.title):''}</bdi></span>${badge(s.machine)}</div></div>`).join('');
// owner, 2026-12-18: each collapsed circle holds a letter for the session's status, as climon1 showed one and as the TUI's
// collapsed drawer does; the letter is black or white, whichever reads on the session's colour.
const LETTER={'Needs attention':'N',Running:'R',Idle:'I',Succeeded:'S',Acknowledged:'A',Starting:'B','Link lost':'L',Dialling:'L',
  Disconnected:'D',Terminating:'T',Removing:'X','Awaiting resources':'W','On hold':'H',Unavailable:'U','Relay full':'Q',Upgrade:'G'};
const letterOf=s=>s.down?'L':s.status.startsWith('Failed')?'F':LETTER[s.status]||(s.status[0]||'?').toUpperCase();
// The theme's own colour decides: black on a light one, white on a dark one.
const onDark=c=>{const v=getComputedStyle(document.documentElement).getPropertyValue(c?'--'+c:'--line').trim(),
  m=v.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);if(!m)return true;const h=m[1].length==3?m[1].replace(/./g,'$&$&'):m[1],
  [r,g,b]=[0,2,4].map(i=>parseInt(h.slice(i,i+2),16));return .299*r+.587*g+.114*b<140};
function renderSide(){side.className=st.rail?'rail':'';
  side.innerHTML=st.rail?`<button class="xp" data-run="sessions.focus" title="Show sessions">${ic('expand',22)}</button>`+S.map((s,i)=>`<button class="dot ${i==st.sel?'sel':''} ${s.status=='Needs attention'?'att':''} ${onDark(s.colour)?'dk':''}" data-sel="${i}" title="${esc(labelText(s))} — ${esc(s.status)}" style="--rc:${colVar(s.colour)}">${letterOf(s)}</button>`).join('')
   :`<div class="hd"><span><span class="nm">c2</span> <span class="stale">as of ${st.asof}</span></span><span><button data-run="sessions.large" title="Search, all columns">${ic('search',22)}</button><button data-run="sessions.focus" title="Collapse">${ic('collapse',22)}</button></span></div>`+smallRows()}
const EXTRA={A:['web.browsers',ic('globe',24),'Browsers'],B:['web.settings',ic('settings',24),'Settings'],C:['web.notifications','',''],D:['web.settings',ic('settings',24),'Settings']};
const tbb=(run,g,w,cls,title)=>`<button class="${cls||''}" data-run="${run}" title="${esc(title||w)}"><span class="g">${g}</span></button>`;
function renderTop(){const s=cur(),d=downRelays(),errTxt=s.down?`${s.machine}: ${RELAYS.find(r=>r.name==s.machine)?.reason||'link lost'}`:st.last?'sent '+st.last:'';
  top_.innerHTML=`<span class="lab" data-run="session.annotations" title="Edit annotations" tabindex="0" role="button">${labelBare(s)}</span>${stl(s)}<span>${ctlText(s)}</span><span>${st.mode}${st.prefix?' · prefix…':''}</span><span class="stale">as of ${st.asof}</span><span class="err"><bdi>${esc(errTxt)}</bdi></span>
   <span class="grp">${RELAYS.length?`<span class="links" data-run="links.open" title="Monitor links" tabindex="0" role="button">${linksSlot()}</span>`:''}<span class="tb">${tbb('palette',ic('commands',24),'Commands','','Commands: '+keysFor('palette'))}${tbb('web.composer',ic('compose',24),'Compose')}${tbb('web.select',ic('copy',24),'Copy','act')}<button data-run="web.font-" title="Smaller font"><span class="g">${ic('fontDec',24)}</span></button><button data-run="web.font+" title="Larger font"><span class="g">${ic('fontInc',24)}</span></button>${tbb('keys.list',ic('keyboard',24),'Keys')}${V=='C'?`<button class="${st.nf.on?'on':''}" data-run="web.notifications" title="Notifications"><span class="g">${st.nf.on?ic('alert',24):ic('alertOff',24)}</span></button>`:tbb(EXTRA[V][0],EXTRA[V][1],EXTRA[V][2])}</span></span>`;
  top_.style.display=st.hidden&&isWide()?'none':'';side.style.display=st.hidden&&isWide()?'none':'';}
function renderStrip(){const s=cur(),d=downRelays(),c=ctlText(s);
  strip.innerHTML=`<span class="lab" data-run="session.annotations">${labelHtml(s)}</span>${stl(s)}${c&&c!='Controlling'?`<span class="dim">${c}</span>`:''}${st.prefix?'<span class="dim">prefix…</span>':''}<span class="stale">${st.asof}</span>${RELAYS.length?`<button class="lk" data-run="links.open" title="Monitor links">${linksMarks()}</button>`:''}<button class="ic" id="kb" title="Keyboard">${ic('keyboard',22)}</button>`}
// owner, 2026-12-17: Settings is the last button of the key row, at the far right with the other blue buttons.
// owner, 2026-12-17: the row's order is a choice the user makes in Settings (a web view preference, one set shared by every
// paired browser), not a config.toml setting: a web view never changes config.toml. The prototype keeps it in memory.
const KLAB={'sessions.large':ic('navigation',20),Left:ic('left',18),Down:ic('down',18),Up:ic('up',18),Right:ic('right',18),pfx:esc(PFXLAB),
  'web.composer':ic('compose',20),'web.select':ic('copy',20),'web.font-':ic('fontDec',20),'web.font+':ic('fontInc',20),'web.settings':ic('settings',20)};
const KNAME={'sessions.large':'Sessions and commands',Left:'Left arrow',Down:'Down arrow',Up:'Up arrow',Right:'Right arrow',pfx:'Prefix ('+PFXSHOW+')',
  'web.composer':'Compose','web.select':'Select and copy','web.font-':'Smaller font','web.font+':'Larger font','web.settings':'Settings'};
const ROW_DEFAULT=['sessions.large','Esc','Tab','Ctrl','Alt','Shift','Left','Down','Up','Right','PgUp','PgDn','Home','End','Del','pfx','web.composer','web.select','web.font-','web.font+','web.settings'];
const ROW_MORE=['F1','F2','F3','F4','F5','F6','F7','F8','F9','F10','F11','F12','|','/','-','~',':'];
const ROW_FIXED=['sessions.large','web.settings'];          // these two can move but not leave: they are the phone's way to everything else
let ROW=[...ROW_DEFAULT],kpick=null,kdragged=false;
const kname=v=>KNAME[v]||v,isCmdKey=v=>v.includes('.');
function buildKeyrow(){keyrow.innerHTML='';
  for(const v of ROW){const isCmd=isCmdKey(v),b=$(`<button class="k ${isCmd?'cmd':''} ${/font|composer|sessions|settings/.test(v)?'keep':''}" data-k="${esc(v)}" title="${esc(kname(v))}">${KLAB[v]||esc(v)}</button>`);
    b.onclick=()=>{if(['Ctrl','Alt','Shift'].includes(v)){st.mods[v]=(st.mods[v]+1)%3;return render()}if(v=='pfx')return press(PKEY,{Ctrl:true});if(isCmd)return run(v);press(v,takeMods());render()};keyrow.append(b)}}
// the key row's editor, a tab of Settings. Tap a key, then tap where it should go; or drag it along the row, into it or out of it.
const kchip=v=>`<button class="kc ${isCmdKey(v)?'cmd':''} ${v==kpick?'pick':''}" data-act="kr.tap" data-k="${esc(v)}" title="${esc(kname(v))}" aria-label="${esc(kname(v))}" aria-pressed="${v==kpick}">${KLAB[v]||esc(v)}</button>`;
function keyEdInner(){const more=ROW_MORE.concat(ROW_DEFAULT).filter(v=>!ROW.includes(v)),p=kpick,inRow=p&&ROW.includes(p),i=ROW.indexOf(p),same=ROW.join()==ROW_DEFAULT.join();
  return `<div class="sub khint">${p?`<b>${esc(kname(p))}</b> is picked. Tap the place in the row where it should go${inRow?', or use the buttons':''}.`:'Tap a key, then tap where it should go. Or drag it: along the row, into it, or out of it.'}</div>
   <div class="kgrid" id="krow">${ROW.map(kchip).join('')}</div>
   <div class="kbar"><button class="btn" data-act="kr.left" title="Move left" ${inRow&&i>0?'':'disabled'}>${ic('left',16)}</button><button class="btn" data-act="kr.right" title="Move right" ${inRow&&i<ROW.length-1?'':'disabled'}>${ic('right',16)}</button>${p&&!inRow?`<button class="btn" data-act="kr.in">Add to the row</button>`:`<button class="btn" data-act="kr.out" ${inRow&&!ROW_FIXED.includes(p)?'':'disabled'}>Take out of the row</button>`}<span class="sp"></span><button class="btn" data-act="kr.reset" ${same?'disabled':''}>Reset key row</button></div>
   ${p&&ROW_FIXED.includes(p)?`<div class="sub">${esc(kname(p))} can move, but stays in the row.</div>`:''}
   <div class="ksub">Not in the row</div>
   <div class="kgrid" id="kmore">${more.map(kchip).join('')||'<span class="sub" style="grid-column:1/-1">Every key is in the row.</span>'}</div>
   <div class="sub">Every paired browser has this same row.${isWide()&&!st.touch?' The row shows on a touch device and in a narrow window.':''}</div>`}
const keyEd=()=>`<div class="kred" id="kred">${keyEdInner()}</div>`;
// only the editor and the row are drawn again, so the sheet stays where it was scrolled to
function drawKeyEd(){const e=el('kred');if(e){const a=document.activeElement,was=e.contains(a)?sig(a):null;e.innerHTML=keyEdInner();
    if(was){const n=[...e.querySelectorAll('button:not([disabled])')];(n.find(x=>sig(x)==was)||e.querySelector('.kc.pick')||n[0])?.focus()}}
  buildKeyrow();render()}
// a drag moves a key within the row, from "Not in the row" into the row, or out of the row (owner, 2026-12-17)
{let d=null;
  document.addEventListener('pointerdown',e=>{const c=e.target.closest&&e.target.closest('#kred .kc');if(!c||e.button>0)return;d={id:e.pointerId,k:c.dataset.k,x:e.clientX,y:e.clientY,on:false}});
  document.addEventListener('pointermove',e=>{if(!d||e.pointerId!=d.id)return;const ed=el('kred'),row=el('krow'),more=el('kmore');if(!ed||!row||!more){d=null;return}
    const me=[...ed.querySelectorAll('.kc')].find(x=>x.dataset.k==d.k);if(!me){d=null;return}
    if(!d.on){if(Math.hypot(e.clientX-d.x,e.clientY-d.y)<8)return;d.on=true;ed.querySelectorAll('.pick').forEach(x=>x.classList.remove('pick'));me.classList.add('drag');ed.classList.add('dragging')}
    e.preventDefault();const t=document.elementFromPoint(e.clientX,e.clientY),c=t&&t.closest&&t.closest('#kred .kc'),g=c?c.parentNode:t&&t.closest&&t.closest('#krow,#kmore');
    if(!g||(g==more&&ROW_FIXED.includes(d.k)))return;                       // the two keys that stay in the row do not leave it
    if(c&&c!=me){const a=[...g.children];g.insertBefore(me,me.parentNode==g&&a.indexOf(me)<a.indexOf(c)?c.nextSibling:c)}
    else if(!c&&me.parentNode!=g)g.append(me);                              // over a grid's empty part: at its end
    row.classList.toggle('into',me.parentNode==row);more.classList.toggle('into',me.parentNode==more)},{passive:false});
  const end=e=>{if(!d||e.pointerId!=d.id)return;const was=d;d=null;if(!was.on)return;const g=el('krow');if(g)ROW=[...g.querySelectorAll('.kc')].map(x=>x.dataset.k);
    const ed=el('kred');if(ed)ed.classList.remove('dragging');kpick=null;kdragged=true;setTimeout(()=>kdragged=false,60);drawKeyEd()};
  document.addEventListener('pointerup',end);document.addEventListener('pointercancel',end)}
// #1304: one wording with the TUI: the status, what happens next, then read-only history
function histWords(s){const r=s.machine&&RELAYS.find(x=>x.name==s.machine);
  const next=!s.down?'':r&&(r.state=='Disconnected'||r.state=='Pair again')?` · Not reconnecting: ${r.name}: ${r.reason||'disconnected here'}`:' · Reconnecting...';
  return `${s.status}${next} · read-only history`}
function renderTermExtras(){tw.querySelectorAll('.placeholder,.banner').forEach(e=>e.remove());const s=cur(),b=term.buffer.active;tw.dataset.asof=st.asof;
  if(s.tooLarge)tw.append($(`<div class="placeholder">This session's screen is too large to show here.<div class="dim">It can still be used from a terminal.</div></div>`));
  else if(s.down||s.final)tw.append($(`<div class="banner">${histWords(s)}</div>`));  // #1304: the TUI's words
  else if(!s.ctl)tw.append($(`<div class="placeholder"><div>This session is not controlled here.</div><button class="big needs-conn" data-run="session.take_control">Take control</button></div>`));
  if(s.cut&&b.viewportY==0&&b.baseY>0)tw.append($('<div class="banner cut">Older history is not shown</div>'));
  if(st.scrolled&&!tw.querySelector('.live'))tw.append($('<button class="chip live" style="right:auto;left:50%;transform:translateX(-50%)">↓ Live</button>'));
  if(!st.scrolled)tw.querySelectorAll('.live').forEach(e=>e.remove())}
tw.addEventListener('click',e=>{if(e.target.classList.contains('live')){term.scrollToBottom()}});
{const rs=renderSide,rt=renderTop,dd=drawDrawer;renderSide=()=>keep(side,rs);renderTop=()=>keep(top_,rt);drawDrawer=()=>keep(drawer,dd)}
function render(){applyLayout();const s=cur();document.documentElement.style.setProperty('--sc',colVar(s.colour));
  // the terminal's frame takes the selected session's colour, as in climon 1; with no colour it is there but not seen, so the terminal never changes size
  tw.style.borderColor=s.colour?colVar(s.colour):'transparent';
  renderBar();renderSide();renderTop();renderStrip();renderTermExtras();
  keyrow.querySelectorAll('.k').forEach(b=>{const m=st.mods[b.dataset.k];b.classList.toggle('m1',m==1||(b.dataset.k=='pfx'&&st.prefix));b.classList.toggle('m2',m==2)});
  document.title=(S.some(x=>x.status=='Needs attention')?'● ':'')+'climon2';
  if(!lost()){try{fit.fit()}catch(e){}}
  el('state').textContent=JSON.stringify({variant:V+': '+NAMES[V],layout:isWide()?'wide (700 px or more)':'phone',touchPrimary:st.touch,font:FONTS[st.fontI][0]+' '+st.font+' px',terminal:term.cols+'x'+term.rows,selected:labelText(s),
    connection:st.conn+(st.gone?' (10 minutes: cleared)':''),lostFor:st.lostFor,overlay:st.ov&&st.ov.kind,notifications:st.nf,lastBytes:st.last},null,1)}

// ---------------------------------------------------------------- full pages
const HOST='k3x9q2-7280.euw.devtunnels.ms';
const pg={step:'code',code:'',msg:'',refused:PAGESTATE=='refused'};
const REFUSED='This browser is no longer paired with this web monitor. It was revoked, or went unused too long.';
const HOWTO='To get a code, run <code>c2 web pair</code> on the machine that runs climon2, or choose <b>Pair a browser</b> in a browser that is already paired.';
function pairInner(){
  if(pg.step=='check')return `<div>Check number</div><div class="num">482 915</div><p>Compare it with the number shown where the pairing was started, and approve it there.</p><p><span class="spin"></span>Waiting for approval in <b>Chrome on Linux</b></p>
     <div><button class="protohint" data-pg="approved">prototype: it is approved</button> <button class="protohint" data-pg="cancelled">prototype: it is cancelled there</button></div>`;
  const msg=pg.msg?`<div class="nmsg" style="margin:0;text-align:left">${esc(pg.msg)}</div>`:'';
  const field=PV=='A'?`<div class="boxes">${[0,1,2,3,4,5,6,7].map(i=>`${i==4?'<span class="gap"></span>':''}<input data-box="${i}" maxlength="1" value="${esc(pg.code[i]||'')}" autocomplete="off" autocapitalize="characters" spellcheck="false" aria-label="Character ${i+1} of 8">`).join('')}</div>`
    :`<input class="one" data-code maxlength="9" value="${esc(pg.code)}" placeholder="${PV=='C'?'':'XXXX XXXX'}" autocomplete="off" autocapitalize="characters" spellcheck="false" aria-label="Pairing code">`;
  return {field,msg}}
const pkBtn='<button class="linkb" data-pg="passkey">Pair again with a passkey</button>';
const forgetBtn=()=>pg.refused?'<button class="linkb" data-pg="forget">Forget this browser</button>':'';
const PAGE={
 pair(){const r=pg.refused?`<div class="refused">${REFUSED}</div>`:'';
   if(PV=='A'){const i=pairInner();return `<div class="pg"><div class="mono" style="font-weight:700;font-size:22px">climon2</div><div class="where">${HOST}</div>${r}<div class="pcard">${pg.step=='check'?i:`<h1>Pair this browser</h1><p>Type the pairing code.</p>${i.field}${i.msg}<button class="big pri" data-pg="submit">Pair</button>`}</div>${pg.step=='code'?`<p class="dim">${HOWTO}</p>${pkBtn}${forgetBtn()}`:''}<div class="dim"><button class="protohint" data-pg="wrong">prototype: wrong code</button> <button class="protohint" data-pg="expired">prototype: code expired</button></div></div>`}
   if(PV=='B'){const i=pairInner(),c=pg.step=='check';return `<div class="pg"><h1>Pair this browser with climon2</h1><div class="where">${HOST}</div>${r}<div class="steps">
      <div class="step ${c?'done':''}"><span class="n">1</span><div><b>Get a pairing code</b><div class="sub">Run <code>c2 web pair</code> on the machine that runs climon2, or choose <b>Pair a browser</b> in a browser that is already paired. Scanning its QR code brings you here with the code filled in.</div></div></div>
      <div class="step ${c?'done':''}"><span class="n">2</span><div><b>Type the code here</b><div style="margin:8px 0;display:flex;gap:8px;flex-wrap:wrap;align-items:center">${c?'<code>K7M4 PX9Q</code>':i.field+'<button class="big pri" data-pg="submit">Pair</button>'}</div>${c?'':i.msg}</div></div>
      <div class="step ${c?'':'off'}"><span class="n">3</span><div><b>Compare the check number</b>${c?`<div style="text-align:center">${i}</div>`:'<div class="sub">This browser and the place you got the code will show the same number. Approve it there.</div>'}</div></div></div>
      ${c?'':`<p class="dim">Lost the pairing on a browser that had a passkey? ${pkBtn}</p>${forgetBtn()}`}<div class="dim"><button class="protohint" data-pg="wrong">prototype: wrong code</button> <button class="protohint" data-pg="expired">prototype: code expired</button></div></div>`}
   const i=pairInner();return `<div class="pg termpg"><div class="hdr"><b class="mono">climon2</b><span class="stl st-Failed">Not paired</span><span class="sp"></span><span class="where">${HOST}</span></div><div class="body">
      ${pg.refused?`<div style="color:var(--red)">${REFUSED}</div><br>`:''}${pg.step=='check'?`<div style="max-width:440px">${i}</div>`:`<div>This browser is not paired with this web monitor.</div><div class="dim" style="font-size:13px">${HOWTO}</div><br>
      <div>Pairing code</div><div style="display:flex;gap:10px;align-items:center;flex-wrap:wrap;margin-top:6px">${i.field}<button class="big pri" data-pg="submit">Pair</button></div><br>${i.msg}<br>${pkBtn} &nbsp; ${forgetBtn()}`}
      <br><br><button class="protohint" data-pg="wrong">prototype: wrong code</button> <button class="protohint" data-pg="expired">prototype: code expired</button></div></div>`},
 insecure(){return `<div class="pg"><div class="mono" style="font-weight:700;font-size:22px">climon2</div><h1>climon2 needs a secure page</h1><p>Open it at an <b>https://</b> address, or at <b>http://localhost</b> on the machine that runs it.</p></div>`},
 manifest(){const cur_=ICON;return `<div class="pg"><h1>On the Home Screen <span class="protohint">prototype page</span></h1><p class="dim">Three icon sketches. The installed app opens with no browser bars (<code>standalone</code>), on the page's own dark background.</p>
   <div class="hs">${['a','b','c'].map(v=>`<div class="ph ${v==cur_?'cur':''}"><img src="icons/icon-${v}-192.png" alt=""><span style="color:#fff;font-size:12px">climon2</span><img class="round" src="icons/icon-${v}-192.png" alt="" style="width:44px;height:44px"><span style="color:#fff;font-size:11px">masked round</span><span style="color:#fff;font-size:11px">${{a:'A: a prompt',b:'B: session rows',c:'C: the name'}[v]}</span></div>`).join('')}</div>
   <pre class="json">${esc(JSON.stringify(MANIFEST,null,1))}</pre></div>`},
};
const MANIFEST={name:'climon2',short_name:'climon2',start_url:'/',scope:'/',display:'standalone',background_color:'#14161b',theme_color:'#14161b',icons:[{src:'/icons/icon-192.<hash>.png',sizes:'192x192',type:'image/png'},{src:'/icons/icon-512.<hash>.png',sizes:'512x512',type:'image/png'},{src:'/icons/icon-maskable-512.<hash>.png',sizes:'512x512',type:'image/png',purpose:'maskable'}]};
function showPage(kind){document.body.classList.add('page');page.innerHTML=PAGE[kind]();const f=page.querySelector('[data-box="0"],[data-code]');if(f&&isWide())f.focus()}
page.addEventListener('input',e=>{const t=e.target;
  if(t.dataset.box!=null){const i=+t.dataset.box;t.value=t.value.toUpperCase();const a=[...page.querySelectorAll('[data-box]')];pg.code=a.map(x=>x.value||' ').join('').trimEnd();if(t.value&&a[i+1])a[i+1].focus()}
  if('code' in t.dataset){pg.code=t.value=t.value.toUpperCase()}});
page.addEventListener('keydown',e=>{const t=e.target;if(e.key=='Enter'){pgAct('submit')}
  if(t.dataset.box!=null&&e.key=='Backspace'&&!t.value){const p=page.querySelector(`[data-box="${+t.dataset.box-1}"]`);if(p){p.focus();p.value='';}}});
page.addEventListener('paste',e=>{if(e.target.dataset.box==null)return;e.preventDefault();pg.code=e.clipboardData.getData('text').replace(/\s/g,'').toUpperCase().slice(0,8);showPage('pair')});
page.addEventListener('click',e=>{const b=e.target.closest('[data-pg]');if(b)pgAct(b.dataset.pg)});
function pgAct(a){
  if(a=='submit'){if(pg.code.replace(/\s/g,'').length<8){pg.msg='A pairing code has 8 characters.'}else{pg.step='check';pg.msg=''}}
  if(a=='wrong'){pg.step='code';pg.msg='That code is not right. Check it and try again.'}
  if(a=='expired'){pg.step='code';pg.code='';pg.msg='That code is no longer good. Start a new pairing to get another.'}
  if(a=='cancelled'){pg.step='code';pg.code='';pg.msg='The pairing was cancelled. Start a new pairing to get another code.'}
  if(a=='passkey'){pg.msg="prototype: the browser's own passkey prompt opens here; with a passkey the browser is paired again at once, with no code."}
  if(a=='forget'){pg.refused=false;pg.msg='This browser has been forgotten: its key is deleted.'}
  if(a=='approved')return go({state:null});
  showPage('pair')}
function go(p){const u=new URL(location);for(const k in p){if(p[k]==null)u.searchParams.delete(k);else u.searchParams.set(k,p[k])}u.searchParams.delete('do');location.href=u}

// ---------------------------------------------------------------- prototype controls
const order=['A','B','C','D'];
el('vl').innerHTML=`${V}<span>: ${NAMES[V]}</span>`;
el('vl').onclick=()=>el('proto').classList.toggle('min');el('vl').title='Fold these controls away';el('pv').onclick=()=>go({variant:order[(order.indexOf(V)+3)%4]});el('nx').onclick=()=>go({variant:order[(order.indexOf(V)+1)%4]});
el('stb').onclick=()=>{const s=el('state');s.style.display=s.style.display=='block'?'none':'block';el('scen').style.display='none'};
el('scb').onclick=()=>{const s=el('scen');s.style.display=s.style.display=='block'?'none':'block';el('state').style.display='none';drawScen()};
function setFont(i){st.fontI=i;const f=FONTS[i][1];document.documentElement.style.setProperty('--mono',f);term.options.fontFamily=f;el('fnt').textContent='Aa '+FONTS[i][0].split(' ')[0];
  (document.fonts&&i?document.fonts.load(`13px ${f.split(',')[0]}`):Promise.resolve()).then(()=>{term.options.fontSize=st.font+1;term.options.fontSize=st.font;render()})}
el('fnt').onclick=()=>setFont((st.fontI+1)%FONTS.length);
const SCENES=[
 ['Connection',[['ok','Connected'],['lost','Lost'],['lost30','Lost, 30 s on'],['restarting','Restarting'],['stopped','Stopped'],['withdrawn','Address withdrawn'],['displaced','Displaced'],['noroom','No room'],['violation','Error'],['upgraded','Upgraded, unsaved text'],['gone10','10 minutes on']],k=>setConn(k),()=>st.gone?'gone10':st.conn],
 ['When notifications are turned on',[['allow','The browser asks'],['blocked','Already blocked'],['unknown','Push host not known'],['iphone','An iPhone Safari tab'],['featureoff','Off on the serving machine']],k=>{st.nf.scene=k;st.nf.msg='';redraw()},()=>st.nf.scene],
 ['Events',[['t.session','Session toast'],['t.link','Link toast'],['t.paired','Browser paired'],['t.taken','Session taken elsewhere'],['t.changed','Annotation changed elsewhere']],k=>EVENTS[k]()],
 ['Pages',[['pair','Pairing page'],['refused','Refused credential'],['nostart','Script did not start'],['insecure','Not a secure page'],['manifest','Home Screen'],['','Back to the web view']],k=>go({state:k||null}),()=>PAGESTATE],
 ['Layout',[['','By width'],['phone','Phone'],['wide','Wide']],k=>go({layout:k||null}),()=>forced||''],
 ['Sessions',[['','7 sessions'],['25','25 sessions'],['60','60 sessions']],k=>go({sessions:k||null}),()=>Q.get('sessions')||''],
];
const EVENTS={
 't.session':()=>{const i=S.findIndex((s,j)=>j!=st.sel&&live(s));const s=S[i];setStatus(s,'Needs attention');toast({kind:'attention',html:labelHtml(s),s});render()},
 't.link':()=>toast({kind:'link',html:`${badge('buildbox')}Link lost`,relay:0}),
 't.paired':()=>toast({kind:'announce',html:'Paired: <bdi>Safari on iPhone</bdi> <code>c41d9e77</code> at <bdi>'+HOST+'</bdi>, by code'}),
 't.taken':()=>{cur().ctl=false;render()},
 't.changed':()=>{st.annMsg='Name: Changed elsewhere';const m=(st.ann?drawer:ovEl||app).querySelector('.mline');if(m)m.textContent=st.annMsg},
};
function drawScen(){el('scen').innerHTML=SCENES.map(([t,items,,curf],gi)=>`<b>${t}</b>${items.map(([k,l])=>`<button class="${curf&&curf()==k?'on':''}" data-g="${gi}" data-k="${k}">${l}</button>`).join('')}`).join('')}
el('scen').onclick=e=>{const b=e.target.closest('button');if(!b)return;SCENES[+b.dataset.g][2](b.dataset.k);drawScen()};

// ---------------------------------------------------------------- start
el('kb')||0;
document.addEventListener('click',e=>{if(e.target.id=='kb'){document.activeElement==cap?cap.blur():cap.focus()}});
function resize(){const v=window.visualViewport;if(!isWide()&&v){app.style.height=v.height+'px';app.style.top=v.offsetTop+'px'}else{app.style.height='';app.style.top=''}
  const ch=applyLayout();render();if(ch&&st.ov)drawOv()}
if(PAGESTATE=='nostart'){applyLayout();app.style.display='none'}            // the script "did not start": the document's static message stays
else{
  el('static').remove();
  buildKeyrow();applyLayout();term.open(el('term'));
  if(window.visualViewport){visualViewport.addEventListener('resize',resize);visualViewport.addEventListener('scroll',resize)}
  addEventListener('resize',resize);resort();resize();show();setFont(st.fontI);
  if(PAGE[PAGESTATE=='refused'?'pair':PAGESTATE])showPage(PAGESTATE=='refused'?'pair':PAGESTATE);
  // ?do=a,b,c runs steps after load, for screenshots: conn:lost30, run:<command>, act:<action>, ev:<event>, nf:<scene>, sel:<n>, colour:<token for the selected session>, press:<[Shift+|Ctrl+]Key as a key press on the focused element>, type:<text into focused field>
  const steps=(Q.get('do')||'').split(',').filter(Boolean);let n=0;
  const step=()=>{const s=steps[n++];if(!s){if(steps.length){const a=document.activeElement;{const h=ovEl&&ovEl.querySelector('.list .hi');document.body.dataset.hi=h?h.dataset.i+' '+h.textContent.trim().slice(0,24):'none'}document.body.dataset.row=[...keyrow.children].map(x=>x.dataset.k).join(' ');document.body.dataset.kbd=a==cap?'up':a.matches&&a.matches('input,textarea')?'up for '+(a.closest('.ov')?'the sheet':'a field'):'down';document.body.dataset.focusNow=a==document.body||a==cap?'session':(a.closest('#side,#top,#drawer')||{id:a.closest('.ov')?'panel':''}).id+' '+(a.dataset.act||'')+' '+(a.dataset.k||a.dataset.id||'')+' '+(a.title||a.dataset.ann||a.dataset.run||a.className||a.tagName)}return}const [k,...r]=s.split(':'),v=r.join(':');
    if(k=='conn')setConn(v);if(k=='run')run(v);if(k=='act')act(v,{i:'0',id:'0d3e77c4',k:'browsers'});if(k=='ev')EVENTS[v]();if(k=='nf'){st.nf.scene=v;redraw()}if(k=='sel')switchTo(+v);if(k=='key'&&st.ovKey)st.ovKey({},v);if(k=='slw')document.documentElement.style.setProperty('--slw',v);if(k=='pg')pgAct(v);if(k=='wheel'&&ovEl)ovEl.querySelector('.list').dispatchEvent(new WheelEvent('wheel',{deltaY:+v,bubbles:true,cancelable:true}));if(k=='sec')act('br.sec',{k:v});if(k=='see'){const x=el(v);if(x)x.scrollIntoView({block:'start'})}if(k=='kr')act('kr.tap',{k:v});if(k=='kract')act('kr.'+v,{});if(k=='drag'){const [f,t]=v.split('>'),q=x=>[...el('kred').querySelectorAll('.kc')].find(c=>c.dataset.k==x),pe=(n,c)=>{const r=c.getBoundingClientRect();(n=='pointerdown'?c:document).dispatchEvent(new PointerEvent(n,{bubbles:true,cancelable:true,pointerId:7,clientX:r.left+r.width/2,clientY:r.top+r.height/2}))};q(f).scrollIntoView({block:'center'});pe('pointerdown',q(f));pe('pointermove',q(t));pe('pointermove',q(f));pe('pointerup',q(f))}if(k=='kb')el('kb').click();if(k=='k')keyrow.querySelector(`[data-k="${v}"]`).click();if(k=='close')closeOv();if(k=='rowend'){keyrow.scrollLeft=1e5;const l=keyrow.lastElementChild.getBoundingClientRect(),r=keyrow.getBoundingClientRect();keyrow.dataset.m=[keyrow.scrollWidth,keyrow.clientWidth,Math.round(keyrow.scrollLeft),Math.round(l.right),Math.round(r.right),innerWidth].join('/')}if(k=='press'){const p=v.split('+'),key=p.pop();(document.activeElement||document.body).dispatchEvent(new KeyboardEvent('keydown',{key:({Esc:'Escape',Up:'ArrowUp',Down:'ArrowDown',Left:'ArrowLeft',Right:'ArrowRight'})[key]||key,bubbles:true,cancelable:true,shiftKey:p.includes('Shift'),ctrlKey:p.includes('Ctrl'),altKey:p.includes('Alt')}))}if(k=='colour')act('ann.colour',{i:String(st.sel),c:v});
    if(k=='type'){const f=document.activeElement;if(f&&'value' in f){f.value=v;f.dispatchEvent(new Event('input',{bubbles:true}))}}
    if(k=='scenes')el('scb').click();setTimeout(step,200)};
  setTimeout(step,300);
}
