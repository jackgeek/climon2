// Drives Chromium through the probe page's desktop steps over the DevTools protocol.
// Run: bun drive-chromium.ts <origin> <empty profile dir> [headless|window] [scale]
// The hidden-tab step is done by bringing a second tab of the same window to the
// front, which hides the probe's tab as a user's tab switch does. The
// network step is skipped: on the machine that runs the probe, cutting the
// network cuts the tunnel's host as well.
const [origin, profile, mode = "window", scaleArg = "1"] = process.argv.slice(2);
if (!origin || !profile) throw new Error("usage: bun drive-chromium.ts <origin> <profile dir> [headless|window] [scale]");
const scale = Number(scaleArg);
const port = 9335;
const args = [`--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", "about:blank"];
if (mode === "headless") args.unshift("--headless=new");
const proc = Bun.spawn(["chromium", ...args], { stdout: "ignore", stderr: "ignore" });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let ver: any;
for (let i = 0; i < 50; i++) { try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); break; } catch { await sleep(200); } }
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const waiting = new Map<number, (v: any) => void>();
ws.onmessage = (m) => {
  const d = JSON.parse(String(m.data));
  if (d.id && waiting.has(d.id)) { waiting.get(d.id)!(d); waiting.delete(d.id); }
  else if (d.method === "Runtime.exceptionThrown") console.log("EXCEPTION", JSON.stringify(d.params.exceptionDetails).slice(0, 400));
};
const call = (method: string, params: object = {}, sessionId?: string) =>
  new Promise<any>((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });

console.log("browser:", ver.Browser);
// The probe page goes in the tab Chromium starts with, which is the one in front.
await sleep(2000);
const { result: { targetInfos } } = await call("Target.getTargets");
const targetId = targetInfos.find((t: any) => t.type === "page").targetId;
const { result: { sessionId } } = await call("Target.attachToTarget", { targetId, flatten: true });
await call("Runtime.enable", {}, sessionId);
await call("Page.navigate", { url: `${origin}/${scale === 1 ? "" : `?scale=${scale}`}` }, sessionId);
const ev = async (expression: string) => (await call("Runtime.evaluate", { expression, userGesture: true, awaitPromise: true, returnByValue: true }, sessionId)).result?.result?.value;
const title = () => ev(`document.getElementById('title').textContent`);
const show = async (label: string) =>
  console.log(new Date().toLocaleTimeString(), label, "|", await ev(`document.getElementById('conn').textContent + ' | ' + document.getElementById('title').textContent + ' | ' + document.visibilityState + ' | ' + document.getElementById('result').textContent.replace(/\\n/g, '; ')`));
const click = (text: string) => ev(`[...document.querySelectorAll('button')].find(b=>b.textContent.startsWith(${JSON.stringify(text)})).click()`);
const until = async (want: (t: string) => boolean, ms: number) => { for (let t = 0; t < ms; t += 500) { if (want(String(await title()))) return true; await sleep(500); } return false; };

await sleep(3000);
await call("Target.activateTarget", { targetId });
for (let i = 0; i < 20 && (await ev("document.visibilityState")) !== "visible"; i++) await sleep(500);
await show("loaded");
await click("Start");
await show("step 2");
await call("Target.createTarget", { url: "about:blank" }); // a new tab comes to the front
await sleep(1000);
await show("other tab in front");
await sleep(600000 * scale + 10000);
await show("before coming back");
await call("Target.activateTarget", { targetId });
await until((t) => t === "Recorded", 70000);
await show("hidden tab result");
await click("Next step");
await click("Skip this step");
for (const n of [1, 2]) {
  await click("Leave and come back");
  await sleep(4000);
  await until((t) => t.startsWith("Leave the page") || t === "Recorded", 15000);
  await sleep(1500);
  await show(`after leaving ${n}`);
}
await sleep(3000);
await show("end");
proc.kill();
process.exit(0);
