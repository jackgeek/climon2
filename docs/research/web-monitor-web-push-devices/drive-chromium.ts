// Drives a headless Chromium at the probe page over the DevTools protocol. Run: bun drive-chromium.ts <empty profile dir>
const port = 9333;
const proc = Bun.spawn(["chromium", "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${process.argv[2]}`, "--no-first-run", "about:blank"], { stdout: "ignore", stderr: "ignore" });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let ver: any;
for (let i = 0; i < 50; i++) { try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); break; } catch { await sleep(200); } }
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const waiting = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const d = JSON.parse(String(m.data)); if (d.id && waiting.has(d.id)) { waiting.get(d.id)!(d); waiting.delete(d.id); } };
const call = (method: string, params: object = {}, sessionId?: string) => new Promise<any>((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
const origin = "http://localhost:8738";
console.log("grant", JSON.stringify((await call("Browser.grantPermissions", { origin, permissions: ["notifications"] })).error ?? "ok"));
const { result: { targetId } } = await call("Target.createTarget", { url: origin + "/" });
const { result: { sessionId } } = await call("Target.attachToTarget", { targetId, flatten: true });
const ev = async (expression: string) => (await call("Runtime.evaluate", { expression, userGesture: true, awaitPromise: true, returnByValue: true }, sessionId)).result?.result?.value;
await sleep(1500);
console.log("env", await ev(`document.getElementById('env').textContent`));
await ev(`document.getElementById('sub-sw').click()`);
for (let i = 0; i < 20; i++) { await sleep(2000); if ((await ev(`document.getElementById("state").textContent`)) !== "not subscribed" || (await ev(`document.getElementById("log").textContent`))) break; }
console.log("state", await ev(`document.getElementById('state').textContent`));
console.log("log", await ev(`document.getElementById('log').textContent`));
await ev(`document.getElementById('delay').value='0'`);
for (const k of ["attention-a", "succeeded-a", "attention-b"]) { await ev(`document.querySelector('[data-send=${k}]').click()`); await sleep(4000); }
console.log("log", await ev(`document.getElementById('log').textContent`));
await sleep(3000);
proc.kill();
process.exit(0);
