// Real product shell, with a deliberately small, in-memory transcript instead of its runtime.
const $ = id => document.getElementById(id);
const phone = window.sketchKind === "phone";
let editing = false, prefix = false, selection = -1, authoredPosition = -1;
$("not-started")?.remove();
$("load-screen")?.remove();
$("view").hidden = false;
$("view").className = phone ? "phone" : "wide";
$("show-drawers").hidden = true;
for (const button of document.querySelectorAll("button")) button.disabled = true;
const styles = document.createElement("style");
styles.textContent = `
  #view { display:grid; height:100%; min-height:0; grid-template-columns:235px minmax(0,1fr); grid-template-rows:52px minmax(0,1fr); }
  #sidebar { grid-area:1/1/-1/2; }
  #header { grid-area:1/2/2/-1; }
  #terminal { grid-area:2/2/-1/-1; display:flex; flex-direction:column; min-height:0; min-width:0; padding:0; }
  #view.phone { grid-template-columns:minmax(0,1fr); grid-template-rows:minmax(0,1fr) 42px 55px; }
  .phone #terminal { grid-area:1/1/2/-1; }
  .phone #key-row { grid-area:2/1/3/-1; display:flex; overflow:auto; gap:4px; padding:2px 6px; background:#1c1f26; }
  .phone #strip { grid-area:3/1/4/-1; }
  #sketch-history { flex:1; min-height:0; overflow:auto; overscroll-behavior:contain; touch-action:pan-y; padding:12px; }
  #transcript { font:13px/1.5 "JetBrains Mono",monospace; white-space:pre-wrap; overflow-wrap:anywhere; margin:0; color:#d5dcdf; }
  .phone #transcript { font-size:11px; }
  #input-line { display:flex; border-top:1px solid #3a3f4b; padding:6px 9px; gap:6px; align-items:center; background:#1c1f26; }
  #draft { min-width:0; width:100%; background:#14161b; border:1px solid #606b79; color:#edf1f8; padding:6px; font:13px monospace; }
  #draft[readonly] { border-style:dashed; }
  #enter-terminal { padding:5px 9px; width:auto; min-width:65px; height:auto; font:11px system-ui; border:1px dashed #c5f58a; }
  #entry-help { margin:0; padding:5px 10px; font:10px/1.4 system-ui; color:#b6c4d5; border-top:1px solid #3a3f4b; }
  #sessions { display:block; } .status { background:#34483a; color:#d4efd5; }
  #header-items, #strip-items { display:flex; align-items:center; min-width:0; gap:8px; overflow:hidden; }
  #header-items bdi, #strip-items bdi { text-overflow:ellipsis; overflow:hidden; white-space:nowrap; }
  #strip-items { flex:1; } #strip-items .machine { font-size:10px; color:#b6bcc5; }
  #list-rows { list-style:none; padding:0; } #list .heading { display:flex; align-items:center; justify-content:space-between; }
  #sketch-close { width:auto; padding:6px 12px; } :focus-visible { outline:3px solid #c5f58a !important; outline-offset:-3px; }
`;
document.head.append(styles);
$("header").hidden = phone;
$("sidebar").hidden = phone;
$("strip").hidden = !phone;
$("key-row").hidden = !phone;
$("sessions").hidden = false;
$("sessions").className = "compact";
$("list-rows").className = "compact";
$("list-title").textContent = "Sessions";
$("terminal").innerHTML = `
  <div id="sketch-history" tabindex="0" role="region" aria-label="Terminal history; scrolling here does not move the story"><pre id="transcript"></pre></div>
  <div id="input-line"><button id="enter-terminal">Enter terminal</button><input id="draft" aria-label="Simulated terminal input" readonly tabindex="-1" autocomplete="off" spellcheck="false"></div>
  <p id="entry-help">Sketch input: activate Enter terminal to experiment.</p>`;
const close = document.createElement("button");
close.id = "sketch-close";
close.textContent = "Close";
$("list").querySelector(".heading").append(close);
function closeList() {
  $("list").hidden = true;
  $("scrim").hidden = true;
  (phone ? $("strip-sessions") : $("open-list")).focus({ preventScroll: true });
}
close.onclick = closeList;
function openList() {
  $("list").hidden = false;
  $("scrim").hidden = false;
  $("list-rows").querySelector("button")?.focus({ preventScroll: true });
}
for (const id of ["strip-sessions", "open-list", "header-sessions"]) {
  $(id).disabled = false;
  $(id).onclick = openList;
}
$("scrim").onclick = closeList;
$("list").addEventListener("keydown", event => {
  if (event.key === "Escape") { event.preventDefault(); closeList(); }
  if (event.key === "Tab") {
    const buttons = [...$("list").querySelectorAll("button:not(:disabled)")].filter(el => el.getClientRects().length);
    const at = buttons.indexOf(document.activeElement);
    event.preventDefault();
    buttons[(at + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length]?.focus();
  }
});
function enter() {
  parent.interact("enter");
  editing = true;
  $("draft").readOnly = false;
  $("draft").focus({ preventScroll: true });
  $("entry-help").textContent = "Terminal input. Ctrl+5, then Tab or Shift+Tab leaves. Scroll outside to restore the story.";
}
$("enter-terminal").onclick = enter;
$("draft").onpointerdown = enter;
$("sketch-history").addEventListener("pointerdown", event => {
  if (event.pointerType !== "touch") enter();
});
$("sketch-history").addEventListener("wheel", () => parent.interact("history"), { passive: true });
$("sketch-history").addEventListener("touchmove", () => parent.interact("history"), { passive: true });
$("sketch-history").addEventListener("keydown", event => {
  if (["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"].includes(event.key)) parent.interact("history");
});
let historyTouch;
$("sketch-history").addEventListener("touchstart", event => {
  historyTouch = { x: event.touches[0].clientX, y: event.touches[0].clientY };
}, { passive: true });
$("sketch-history").addEventListener("touchend", event => {
  if (historyTouch && Math.hypot(event.changedTouches[0].clientX - historyTouch.x,
    event.changedTouches[0].clientY - historyTouch.y) < 8) enter();
  historyTouch = null;
}, { passive: true });
$("draft").oninput = event => parent.interact("draft", event.target.value);
$("draft").onkeydown = event => {
  if (event.ctrlKey && event.key === "5") {
    event.preventDefault();
    prefix = true;
    $("entry-help").textContent = "Ctrl+5 pending. Tab or Shift+Tab leaves terminal input.";
    return;
  }
  if (event.key === "Tab") {
    event.preventDefault();
    if (prefix) {
      editing = false;
      $("draft").readOnly = true;
      prefix = false;
      $("entry-help").textContent = "Outside terminal input. Activate Enter terminal to enter again.";
      parent.leaveMonitor(event.shiftKey);
    }
    return;
  }
  prefix = false;
  if (event.key === "Enter") { event.preventDefault(); parent.interact("submit"); }
};
let start;
$("strip").addEventListener("touchstart", event => {
  start = { x: event.touches[0].clientX, y: event.touches[0].clientY };
}, { passive: true });
$("strip").addEventListener("touchend", event => {
  if (!start) return;
  const dx = event.changedTouches[0].clientX - start.x;
  const dy = event.changedTouches[0].clientY - start.y;
  start = null;
  if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(dy)) parent.interact("select", (selection + (dx < 0 ? 1 : 2)) % 3);
}, { passive: true });
function rows(container, state) {
  container.replaceChildren(...state.sessions.map((session, index) => {
    const li = document.createElement("li"), button = document.createElement("button");
    button.dataset.session = String(index);
    button.setAttribute("aria-current", String(index === state.selected));
    button.style.setProperty("--edge", ["#bb9af7", "#9ece6a", "#7dcfff"][index]);
    button.innerHTML = `<span><bdi class="name"></bdi><bdi class="status"></bdi></span><span><bdi class="title"></bdi><bdi class="machine"></bdi></span>`;
    button.querySelector(".name").textContent = session.name;
    button.querySelector(".status").textContent = index === 0 && state.position >= .4 ? "Needs attention" : index === 0 ? "Running" : "Idle";
    button.querySelector(".title").textContent = session.tool;
    button.querySelector(".machine").textContent = session.machine;
    button.onclick = () => {
      editing = false;
      parent.interact("select", index);
      if (!$("list").hidden) closeList();
    };
    li.append(button);
    return li;
  }));
}
window.draw = state => {
  const session = state.sessions[state.selected];
  const reset = !state.experiment && authoredPosition !== state.position;
  if (selection !== state.selected || reset) {
    editing = false;
    prefix = false;
    $("draft").readOnly = true;
  }
  if (!state.experiment) authoredPosition = state.position;
  selection = state.selected;
  // Keep the actual row nodes while typing so focus never vanishes mid-experiment.
  const signature = `${state.selected}:${state.position >= .4}`;
  if ($("sessions").dataset.signature !== signature) {
    rows($("sessions"), state);
    rows($("list-rows"), state);
    $("sessions").dataset.signature = signature;
  }
  const transcript = (session.capture ? parent.PI_REFERENCE[window.sketchKind] : "") + session.text;
  if ($("transcript").textContent !== transcript) {
    $("transcript").textContent = transcript;
    $("sketch-history").scrollTop = $("sketch-history").scrollHeight;
  }
  if ($("draft").value !== session.draft) $("draft").value = session.draft;
  if (!editing) $("entry-help").textContent = "Sketch input: Enter terminal to experiment. Scroll outside to restore.";
  for (const id of ["header-items", "strip-items"]) {
    $(id).replaceChildren();
    for (const [cls, text] of [["machine", session.machine], ["name", session.name]]) {
      const el = document.createElement("bdi");
      el.className = cls;
      el.textContent = text;
      $(id).append(el);
    }
  }
  $("strip").style.setProperty("--edge", ["#bb9af7", "#9ece6a", "#7dcfff"][selection]);
};
parent.monitorReady(window, window.sketchKind);
