// Throwaway local peer for the product's signed-in web view. No sign-in or transport.
import { webView } from "../src/web-view";
import { Bar } from "../src/bar";
import { Outage } from "../src/loss";
import { Violations } from "../src/violations";
import type { Wire } from "../src/connection";
import { ShellActivity } from "./activity";
import { mouseSwipe } from "./mouse-swipe";
import { Shell, help } from "./shell";
import { previewKeyboard } from "./keyboard";

declare const FIXTURE: any;
const { setup, preferences, bindings, row } = FIXTURE;
// Only the preview frame simulates a phone. Its wide mode has a large screen
// but keeps the visitor's actual input device. Live queries follow resizing.
const media = window.matchMedia.bind(window);
window.matchMedia = query => {
  if (query === "(pointer: coarse) and (hover: none)")
    return media(`(width < ${setup.wide_from_px}px), ${query}`);
  if (query === "(min-device-width: 600px) and (min-device-height: 600px)")
    return media(`(min-width: ${setup.wide_from_px}px)`);
  return media(query);
};
const element = (id: string) => document.getElementById(id)!;
mouseSwipe(element("key-row"));
element("not-started").remove();
const view = webView({
  bar: new Bar({
    bar: element("lost"), says: element("lost-says"), at: element("lost-at"),
    trying: element("lost-trying"), retry: element("lost-retry"), more: element("lost-more"), view: element("view"),
  }),
  outage: new Outage(Date.now, () => {}),
  violations: new Violations(), forgets: () => {}, tapped: () => null, resumed: null,
});

const opening = "Editing parser.rs...\r\n";
const sessions = [
  { id: "1", name: "Build logs", colour: "cyan", text: "$ cargo build\r\n   Compiling parser-playground\r\n   Finished dev profile\r\n\r\nBuild successful.\r\n", draft: "" },
  { id: "2", name: "Coding assistant", colour: "magenta", text: opening, draft: "" },
  { id: "3", name: "Shell", colour: "green", text: help + "\r\n$ ", draft: "" },
];
const [logs, assistant, shell] = sessions;
let current = logs;
let phase: "editing" | "idle" | "working" | "question" | "testing" | "reviewing" = "editing";
const pending = new Set<typeof current>();
const acknowledged = new Set<typeof current>();
let acknowledge = false;
let viewed = false;
let work: number | undefined;
const program = new Shell(text => {
  if (shell.draft) shell.text = (shell.text + text).slice(-32000);
  else append(shell, text);
}, () => {
  // A delayed response belongs before any line already being typed.
  if (current === shell && shell.draft) show();
  list();
});
parent.document.getElementById("shell-help")!.textContent = help;
let restoration = 0;
let required = 0;
let ready = false;
let size = { columns: 44, rows: 25 };
let shellSize = size;
const activity = new ShellActivity(() => {
  const { columns, rows } = shellSize;
  const lines = (shell.text + shell.draft).split("\r\n").slice(-rows);
  const screen = lines.flatMap(line => {
    const wrapped = [];
    for (let i = 0; i < line.length; i += columns) wrapped.push(line.slice(i, i + columns));
    return wrapped.length ? wrapped : [""];
  });
  return { columns, rows, text: screen.slice(-rows).join("\n") };
}, expired => expired ? alertSession(shell) : list());
let paste: { id: number; restoration: number; text: string } | undefined;
const encode = new TextEncoder();
const limit = parent.document.getElementById("limit")!;
const wire: Wire = {
  onmessage: null, onclose: null,
  close(code) { throw new Error(`Local wire closed: ${code}`); },
  send(data) {
    queueMicrotask(() => {
      if (typeof data === "string") return request(JSON.parse(data));
      if (ready && data[4] === 0 && new DataView(data.buffer, data.byteOffset).getUint32(0) === restoration)
        input(new TextDecoder().decode(data.slice(5)));
    });
  },
};
function say(message: object) {
  wire.onmessage?.({ data: JSON.stringify(message) });
}
function bytes(text: string) {
  const data = encode.encode(text);
  for (let i = 0; i < data.length; i += 65536) wire.onmessage?.({ data: data.slice(i, i + 65536).buffer });
  return data.length;
}
function status() {
  parent.document.getElementById("state")!.textContent =
    `${current.name} · ${ready ? "ready" : "drawing"} / Assistant: ${phase}${pending.has(assistant) ? " · needs attention" : ""} / Shell: ${sessionStatus(shell).status}${program.busy ? " · busy" : ""}`;
  parent.document.getElementById("interrupt")!.hidden = !program.busy;
  const busy = phase !== "idle" && phase !== "editing";
  parent.document.getElementById("skip")!.toggleAttribute("disabled", busy || !parent.document.getElementById("startup")!.hidden);
  const cancel = parent.document.getElementById("cancel")!;
  cancel.hidden = !busy;
  cancel.textContent = phase === "question" ? "Cancel question" : "Cancel work";
  (parent as any).guideHint(current === assistant, phase === "question");
}
function sessionStatus(s: typeof current) {
  if (pending.has(s)) return {state:"needs_attention", letter:"!", status:"Needs attention"};
  if (acknowledged.has(s)) return {state:"acknowledged", letter:"A", status:"Acknowledged"};
  const running = s === assistant ? !["idle", "question"].includes(phase) : s === shell && activity.running;
  return running ? {state:"running", letter:"R", status:"Running"} : {state:"idle", letter:"I", status:"Idle"};
}
function list() {
  say({ type: "sessions", complete: true, gone: [], rows: sessions.map(s => {
    return { ...row, session: s.id, name: s.name, colour: s.colour, title: s === assistant ? "Editing parser.rs" : "parser-playground",
      ...sessionStatus(s) };
  }) });
  say({type:"monitor", starting:null, discovery_error:null, attention: pending.size});
  status();
}
function show() {
  ready = false;
  if (current === shell) shellSize = size;
  say({type:"show", session:current.id, restoration: ++restoration, ...size});
  required = bytes(current.text + current.draft);
  status();
}
function select(id: string) {
  limit.hidden = true;
  current = sessions.find(s => s.id === id)!;
  acknowledge = pending.has(current);
  if (toastSession === current) dismissToast();
  say({type:"selection", session:id, view:"live", control:"controlling", message:null, older_omitted:false});
  show();
}
function acknowledgeViewed() {
  if (!acknowledge || !ready || !viewed) return;
  acknowledge = false;
  if (pending.delete(current)) acknowledged.add(current);
  list();
}
function append(s: typeof current, text: string) {
  s.text = (s.text + text).slice(-32000);
  if (s === current) bytes(text);
}
let toast = 0;
let toastSession: typeof current | undefined;
function dismissToast() {
  toastSession = undefined;
  say({type:"toast", toast:null});
}
function alertSession(session: typeof current, preview = false) {
  acknowledged.delete(session);
  pending.add(session);
  list();
  if (preview || current === session) return;
  toastSession = session;
  const id = ++toast;
  say({type:"toast", toast:{id, kind:"attention", session:session.id, machine:null, state:null,
    text:`${session.name} · Needs attention`, detail:null, remaining_ms:6000}});
  setTimeout(() => { if (id === toast) dismissToast(); }, 6000);
}
function assistantOutput(text: string) {
  if (!assistant.draft) return append(assistant, text);
  assistant.text = (assistant.text + text).slice(-32000);
  if (current === assistant) show();
}
function finish(text: string, question = false, preview = false) {
  phase = question ? "question" : "idle";
  assistantOutput(text + "\r\n> ");
  alertSession(assistant, preview);
}
function clearAssistantAttention() {
  pending.delete(assistant);
  acknowledged.delete(assistant);
  if (current === assistant) acknowledge = false;
  if (toastSession === assistant) dismissToast();
}
function cancelAssistant() {
  if (current === assistant) limit.hidden = true;
  clearTimeout(work);
  clearAssistantAttention();
  assistant.text = (assistant.text + assistant.draft).slice(-32000);
  assistant.draft = "";
  phase = "idle";
  append(assistant, "^C\r\n> ");
  list();
}
function edit() {
  if (phase !== "idle") return;
  clearAssistantAttention();
  phase = "working";
  assistantOutput(opening);
  list();
  work = window.setTimeout(() => finish("Run the tests? [y/n]", true), 5000);
}
function answer(line: string) {
  const command = line.trim().toLowerCase();
  if (phase === "question") {
    if (["y","yes"].includes(command)) {
      phase = "testing";
      append(assistant, "Running tests...\r\n");
      work = window.setTimeout(() => finish("42 passed. Even the one nobody touches."), 2000);
    } else if (["n","no"].includes(command)) {
      phase = "idle";
      append(assistant, "Tests skipped. Confidence remains unmeasured.\r\n> ");
    } else append(assistant, "Please answer y or n, or cancel\r\n> ");
  } else if (phase !== "idle") append(assistant, "Still working — cancel first\r\n");
  else if (command === "fix the parser") edit();
  else if (command === "review my code") {
    phase = "reviewing";
    append(assistant, "Reviewing...\r\n");
    work = window.setTimeout(() => finish("The parser is brave. The tests would prefer evidence."), 3000);
  } else append(assistant, (command === "tell me a joke" ? "A parser walks into a bar. Unexpected token." :
    "My simulated brain knows: fix the parser, review my code, tell me a joke.") + "\r\n> ");
  list();
}
function interrupt() {
  if (current === shell) limit.hidden = true;
  program.interrupt();
  shell.text = (shell.text + shell.draft).slice(-32000);
  shell.draft = "";
  append(shell, "^C\r\n$ ");
  list();
}
function erase(line: string) {
  const last = line.charCodeAt(line.length - 1);
  return line.slice(0, last >= 0xdc00 && last <= 0xdfff ? -2 : -1);
}

// Keep runs of ordinary text together, including across transport parts.
function* edits(text: string) {
  for (const [edit] of text.matchAll(/[^\x00-\x08\x0a-\x1f\x7f-\x9f]+|[\r\n\x03\x7f]/g)) yield edit;
}

// Preflight the whole edit before sending even its first Enter to a session.
function fits(draft: string, text: string) {
  let line = draft;
  for (const key of edits(text)) {
    if (key === "\r" || key === "\n" || key === "\x03") {
      if (encode.encode(line).length > 4096) return false;
      line = "";
    } else if (key === "\x7f") {
      if (encode.encode(line).length > 4096) return false;
      line = erase(line);
    } else {
      line += key;
      if (line.length > 4096) return false;
    }
  }
  return encode.encode(line).length <= 4096;
}
function input(text: string) {
  const recall = current === shell && /^\x1b[\[O][AB]$/.test(text);
  if (current === logs || (text.startsWith("\x1b") && !recall)) return;
  limit.hidden = recall || fits(current.draft, text);
  if (!limit.hidden) return;
  const wasRunning = activity.running;
  if (current === shell) activity.input();
  acknowledge = false;
  if (pending.delete(current) || acknowledged.delete(current) || wasRunning !== activity.running) list();
  if (recall) {
    shell.draft = program.recall(shell.draft, text.endsWith("A") ? -1 : 1);
    show();
    return;
  }
  for (const key of edits(text)) {
    if (key === "\x03") {
      if (current === shell) { interrupt(); continue; }
      cancelAssistant();
    } else if (key === "\r" || key === "\n") {
      const line = current.draft;
      current.draft = "";
      if (!line.trim()) {
        if (line) show();
        continue;
      }
      current.text = (current.text + line + "\r\n").slice(-32000);
      bytes("\r\n");
      if (current === assistant) answer(line);
      else program.submit(line);
    } else if (key === "\x7f") {
      if (!current.draft) continue;
      current.draft = erase(current.draft);
      bytes("\b \b");
    } else {
      current.draft += key;
      bytes(key);
    }
  }
}
function request(m: any) {
  const success = () => say({type:"result", id:m.id, error:null});
  switch (m.type) {
    case "ping": return say({type:"pong"});
    case "ack":
      if (m.restoration === restoration && !ready && m.bytes >= required) {
        ready = true;
        (parent as any).ready();
        acknowledgeViewed();
        status();
      }
      return;
    case "report":
      viewed = m.visible && m.focused && m.presence === "viewed" && !m.scrolled;
      if (m.size && (size.columns !== m.size.columns || size.rows !== m.size.rows)) { size = m.size; show(); }
      acknowledgeViewed();
      return;
    case "session_select": select(m.session); return success();
    case "session_acknowledge":
      if (m.session === current.id && pending.has(current)) { acknowledge = true; acknowledgeViewed(); }
      return success();
    case "attention_jump": {
      const latest = [...pending].at(-1);
      if (latest) select(latest.id);
      return success();
    }
    case "toast_dismissed": if (m.toast === toast) dismissToast(); return;
    case "preference_set":
      preferences[m.name] = m.value;
      say(preferences);
      return success();
    case "paste": paste = {...m, text:""}; return;
    case "part":
      if (paste && paste.id === m.id) {
        paste.text += m.text;
        say({type:"part_ack", id:m.id, number:m.number});
        if (m.last) {
          if (ready && paste.restoration === restoration) input(paste.text);
          paste = undefined;
          return success();
        }
      }
      return;
    default:
      if (m.id !== undefined) say({type:"result", id:m.id, error:{code:"unavailable", text:"Not available in this prototype"}});
  }
}
view.begins(wire, true);
say({...setup, notifications:false});
say(bindings);
list();
select("1");
say(preferences);
setInterval(() => say({type:"ping"}), 5000);
(window as any).demo = {
  select,
  cancel: cancelAssistant,
  hideKeyboard: previewKeyboard(),
  interrupt() {
    if (!program.busy) return;
    activity.input();
    pending.delete(shell);
    acknowledged.delete(shell);
    interrupt();
  },
  guide() {
    clearTimeout(work);
    clearAssistantAttention();
    select("1");
    assistant.text = opening;
    assistant.draft = "";
    finish("Run the tests? [y/n]", true, true);
  },
  explore() {
    if (phase === "editing") {
      phase = "idle";
      assistant.text = "Simulated assistant. Try: fix the parser\r\n> ";
      if (current === assistant) show();
      list();
    }
  },
  request: edit,
};
