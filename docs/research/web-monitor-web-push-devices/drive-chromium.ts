// Drives a headless Chromium through the guided probe page over the DevTools protocol. Run: bun drive-chromium.ts <empty profile dir>
const port = 9334;
const proc = Bun.spawn(["chromium", "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${process.argv[2]}`, "--no-first-run", "about:blank"], { stdout: "ignore", stderr: "ignore" });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let ver: any;
for (let i = 0; i < 50; i++) { try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); break; } catch { await sleep(200); } }
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const waiting = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const d = JSON.parse(String(m.data)); if (d.id && waiting.has(d.id)) { waiting.get(d.id)!(d); waiting.delete(d.id); } else if (d.method === "Runtime.exceptionThrown") console.log("EXCEPTION", JSON.stringify(d.params.exceptionDetails).slice(0, 400)); };
const call = (method: string, params: object = {}, sessionId?: string) => new Promise<any>((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
const origin = "http://localhost:8738";
await call("Browser.grantPermissions", { origin, permissions: ["notifications"] });
const { result: { targetId } } = await call("Target.createTarget", { url: origin + "/" });
const { result: { sessionId } } = await call("Target.attachToTarget", { targetId, flatten: true });
await call("Runtime.enable", {}, sessionId);
const ev = async (expression: string) => (await call("Runtime.evaluate", { expression, userGesture: true, awaitPromise: true, returnByValue: true }, sessionId)).result?.result?.value;
const show = async (label: string) => console.log(label, "|", await ev(`document.getElementById('title').textContent + ' | ' + document.getElementById('count').textContent + ' | ' + [...document.querySelectorAll('#buttons button')].map(b=>b.textContent).join(' / ') + ' | note: ' + document.getElementById('note').textContent`));
const click = (text: string) => ev(`[...document.querySelectorAll('#buttons button')].find(b=>b.textContent.startsWith(${JSON.stringify(text)})).click()`);
await sleep(2000); await show("start");
await click("Subscribe");
for (let i = 0; i < 25; i++) { await sleep(2000); if ((await ev(`document.getElementById('title').textContent`)) !== "Turn notifications on") break; }
await show("after subscribe");
await click("Send in 10 s"); await sleep(12500); await click("It arrived"); await show("step 3");
await click("Send in 10 s"); await sleep(12500); await click("One"); await show("step 4");
await click("This window"); await show("step 5");
await click("Nothing opened"); await click("Nothing opened"); await show("step 7");
await click("Send the four"); await sleep(14000); await click("Only the visible"); await show("step 8");
await ev(`location.reload()`); await sleep(2500); await show("after reload");
console.log("log:", await ev(`document.getElementById('log').textContent`));
proc.kill(); process.exit(0);
