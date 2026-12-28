// Throwaway layout experiment. Story position, not elapsed time, is the only clock.
const $ = id => document.getElementById(id);
const variants = { A: "One stage", B: "Story beside device", C: "Separate shots" };
const beats = [
  { at: 0, time: 640, chapter: "At your desk", title: "Leave the desk.<br>Not the work.", detail: "Search is underway on your dev box.", action: "Pointer selects Search agent" },
  { at: .18, time: 655, chapter: "Step away", title: "Keep your day.", detail: "The desk view leaves. Work continues.", action: "No terminal input" },
  { at: .40, time: 695, chapter: "On your phone", title: "A nudge.<br>You are needed.", detail: "A notification in the story's phone.", action: "Tap the notification" },
  { at: .58, time: 696, chapter: "Same work", title: "See what needs you.", detail: "Pi shows the dev box's verification failure.", action: "Tap opens Search agent" },
  { at: .78, time: 697, chapter: "Another session", title: "Your dev box.<br>In your hand.", detail: "Switch from Pi to the dev-box Bash session.", action: "Swipe the bottom strip to Dev-box shell" },
  { at: .90, time: 698, chapter: "A terminal, anywhere", title: "Get the full picture.", detail: "Inspect space before choosing what to clear.", action: "Type df -h, then press Enter" },
  { at: 1, time: 700, chapter: "The transition ends", title: "Carry on.", detail: "The phone leaves; the next scene is not specified here.", action: "Phone exits the shot" },
];
const monitors = {};
const state = window.sketch = {
  position: 0, ready: false, experiment: false, selected: 0, cleared: false,
  sessions: [], reduced: matchMedia("(prefers-reduced-motion: reduce)").matches,
};
const working = "pi 1.12.0\n\nImplementing the search feature...\nChecking filters and empty results.\n\nopen-source-model";
const shell = "$ pwd\n/home/dev/search-project\n\n$ ";
function authored() {
  state.selected = state.position >= .78 && state.position < 1 ? 1 : 0;
  state.cleared = false;
  state.sessions = [
    { name: "Search agent", machine: "Dev box", tool: "Pi", draft: "", capture: state.position >= .4, text: state.position >= .4 ? "" : working },
    { name: "Dev-box shell", machine: "Dev box", tool: "Bash", draft: "", text: state.position >= .9 ? shell + "df -h\nFilesystem  Size  Used Avail Use% Mounted on\n/dev/nvme0  120G  119G  1G   99% /\n\n$ " : shell },
    { name: "Search project", machine: "Desk computer", tool: "Bash", draft: "", text: "$ git status --short\n M src/search.ts\n\n$ " },
  ];
}
function beatIndex() {
  return beats.findLastIndex(beat => state.position + .001 >= beat.at);
}
function timeText() {
  const i = beatIndex();
  const beat = beats[i], next = beats[i + 1] ?? beat;
  const fraction = next.at === beat.at ? 0 : (state.position - beat.at) / (next.at - beat.at);
  const minutes = Math.floor(beat.time + (next.time - beat.time) * fraction);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}
function render() {
  const index = beatIndex(), beat = beats[index], p = state.position;
  const variant = document.body.dataset.variant;
  const isPhone = p >= .28 && p < .99;
  const notification = p >= .34 && p < .56;
  document.body.dataset.shot = isPhone ? "phone" : p >= .99 ? "exit" : "desk";
  document.body.dataset.reduced = String(state.reduced);
  $("clock").textContent = $("phone-time").textContent = timeText();
  $("chapter").textContent = beat.chapter;
  $("caption").innerHTML = beat.title;
  $("detail").textContent = beat.detail;
  $("interaction").textContent = state.experiment ? "Your experiment" : "Story";
  $("illustration").hidden = state.experiment || p >= .99;
  $("gesture").textContent = beat.action;
  $("routing").textContent = state.experiment ? "Your changes stay here until you move the story." : "Scroll outside the monitor for story time.";
  $("desk-device").hidden = isPhone || p >= .99;
  $("phone-device").hidden = !isPhone;
  $("phone-frame").inert = notification || !isPhone;
  $("desk-frame").inert = isPhone || p >= .99;
  $("notification").hidden = !notification;
  $("notification").querySelector(".lock-clock").textContent = timeText();
  for (const [i, el] of [...$("rail").children].entries()) el.setAttribute("aria-current", i === index ? "step" : "false");
  if (state.reduced || variant === "C") {
    $("desk-device").style.transform = "none";
    $("desk-device").style.opacity = "1";
    $("phone-device").style.transform = "none";
    $("phone-device").style.opacity = "1";
  } else {
    const depart = Math.max(0, (p - .14) / .14);
    $("desk-device").style.transform = variant === "A" ? `scale(${1 - depart * .2}) translateY(${-depart * 45}px)` : `translateY(${-depart * 70}px)`;
    $("desk-device").style.opacity = String(1 - depart * .75);
    const arrive = Math.max(0, Math.min(1, (p - .28) / .10));
    const leave = Math.max(0, (p - .94) / .05);
    $("phone-device").style.transform = `translateY(${(1 - arrive) * 90 - leave * 90}px)`;
    $("phone-device").style.opacity = String(Math.max(0, arrive - leave));
  }
  $("position").value = String(Math.round(p * 100));
  $("position").setAttribute("aria-valuetext", `${timeText()}, ${beat.chapter}`);
  $("state").textContent = JSON.stringify({
    variant: `${variant}: ${variants[variant]}`, story: `${Math.round(p * 100)}%`,
    clock: timeText(), chapter: beat.chapter, mode: state.experiment ? "experiment" : "authored",
    selected: state.sessions[state.selected]?.name,
    drafts: state.sessions.map(s => [s.name, s.draft]), cacheCleared: state.cleared,
    motion: state.reduced ? "still frames" : "scroll-linked only", sound: "silent",
    placement: isPhone ? p >= .94 ? "phone exits" : p < .38 ? "phone enters" : "phone pinned" : p >= .99 ? "devices out" : "wide web layout",
  }, null, 2);
  for (const monitor of Object.values(monitors)) monitor.draw(state, notification);
  fitDesktop();
}
function storyPosition(value) {
  state.position = Math.max(0, Math.min(1, value));
  state.experiment = false;
  authored();
  render();
}
function navigate(value) {
  const max = $("journey").offsetHeight - innerHeight;
  storyPosition(value);
  window.scrollTo({ top: value * max, behavior: "instant" });
}
function switchVariant(delta) {
  const keys = Object.keys(variants);
  const current = keys.indexOf(document.body.dataset.variant);
  const variant = keys[(current + delta + keys.length) % keys.length];
  const url = new URL(location.href);
  url.searchParams.set("variant", variant);
  history.replaceState(null, "", url);
  applyVariant(variant);
}
function applyVariant(variant) {
  document.body.dataset.variant = variants[variant] ? variant : "A";
  const current = document.body.dataset.variant;
  $("variant-label").textContent = `${current} / ${variants[current]}`;
  render();
}
function fitDesktop() {
  const box = $("desk-frame").parentElement;
  const width = box.clientWidth;
  const scale = width / 1200;
  $("desk-frame").style.height = `${box.clientHeight / Math.max(scale, .01)}px`;
  $("desk-frame").style.transform = `scale(${scale})`;
}
window.monitorReady = (monitor, kind) => {
  monitors[kind] = monitor;
  state.ready = Object.keys(monitors).length === 2;
  render();
};
window.interact = (action, value) => {
  state.experiment = true;
  if (action === "select") state.selected = value;
  if (action === "draft") state.sessions[state.selected].draft = value;
  if (action === "submit") {
    const session = state.sessions[state.selected];
    const command = session.draft.trim();
    let response = "Not supported in this bounded sketch. Try df -h, du -sh .cache/search-build, no, or retry verification in Pi.";
    if (/^(no|n)$/i.test(command)) response = "No files changed. Your choice stays at this story position.";
    else if (state.selected === 1 && command === "df -h") response = state.cleared ? "/dev/nvme0  120G  107G  13G  90% /" : "/dev/nvme0  120G  119G  1G  99% /";
    else if (state.selected === 1 && command === "du -sh .cache/search-build") response = state.cleared ? "0  .cache/search-build" : "12G  .cache/search-build (disposable build cache)";
    else if (state.selected === 1 && command === "rm -rf .cache/search-build") {
      state.cleared = true;
      response = "Disposable build cache cleared in this simulation.";
    } else if (state.selected === 0 && /^retry( verification)?$/i.test(command)) {
      response = state.cleared ? "Verification passed. The Bash session did not notify Pi; you explicitly requested this retry." : "Verification failed: No space left on device. No cleanup has happened in this experiment.";
    }
    session.text += `\n${state.selected === 0 ? "> " : "$ "}${command}\n${response}\n`;
    session.draft = "";
  }
  render();
};
window.leaveMonitor = backwards => {
  (backwards ? $("previous-beat") : $("position")).focus({ preventScroll: true });
};
$("reduced").checked = state.reduced;
$("reduced").onchange = event => { state.reduced = event.target.checked; render(); };
$("position").oninput = event => navigate(Number(event.target.value) / 100);
$("previous-beat").onclick = () => navigate([...beats].reverse().find(beat => beat.at < state.position - .005)?.at ?? 0);
$("next-beat").onclick = () => navigate(beats.find(beat => beat.at > state.position + .005)?.at ?? 1);
$("previous-variant").onclick = () => switchVariant(-1);
$("next-variant").onclick = () => switchVariant(1);
document.addEventListener("keydown", event => {
  if (event.target.closest("input,textarea,[contenteditable=true]")) return;
  if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
    event.preventDefault();
    switchVariant(event.key === "ArrowLeft" ? -1 : 1);
  }
});
window.addEventListener("scroll", () => {
  const max = $("journey").offsetHeight - innerHeight;
  storyPosition(scrollY / max);
}, { passive: true });
window.addEventListener("resize", () => {
  const max = $("journey").offsetHeight - innerHeight;
  // Resizing changes composition, not the visitor's experiment.
  state.position = Math.max(0, Math.min(1, scrollY / max));
  render();
});
$("rail").innerHTML = beats.slice(0, -1).map(beat => `<li>${beat.chapter}</li>`).join("");
authored();
applyVariant(new URLSearchParams(location.search).get("variant") ?? "A");
for (const kind of ["desk", "phone"]) {
  const script = `<script>window.sketchKind = "${kind}";<\/script><script src="monitor.js"><\/script>`;
  $(`${kind}-frame`).srcdoc = window.MONITOR_REFERENCE.replace("</body>", `${script}</body>`);
}
