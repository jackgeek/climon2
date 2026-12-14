// Drives a headless Chromium through an ngrok address to see what the worker
// and its subscription do once ngrok's warning-page cookie is gone.
// Run: bun drive-ngrok-cookie.ts <empty profile dir> <https://...ngrok-free.app>
const port = 9335;
const origin = process.argv[3].replace(/\/$/, "");
const proc = Bun.spawn(["chromium", "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${process.argv[2]}`, "--no-first-run", "about:blank"], { stdout: "ignore", stderr: "ignore" });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
let ver: any;
for (let i = 0; i < 50; i++) { try { ver = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); break; } catch { await sleep(200); } }
const ws = new WebSocket(ver.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const waiting = new Map<number, (v: any) => void>();
ws.onmessage = (m) => { const d = JSON.parse(String(m.data)); if (d.id && waiting.has(d.id)) { waiting.get(d.id)!(d); waiting.delete(d.id); } };
const call = (method: string, params: object = {}, sessionId?: string) => new Promise<any>((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
await call("Browser.grantPermissions", { origin, permissions: ["notifications"] });
const { result: { targetId } } = await call("Target.createTarget", { url: origin + "/" });
const { result: { sessionId } } = await call("Target.attachToTarget", { targetId, flatten: true });
await call("Runtime.enable", {}, sessionId);
const ev = async (expression: string) => {
  const r = await call("Runtime.evaluate", { expression, userGesture: true, awaitPromise: true, returnByValue: true }, sessionId);
  return r.result?.exceptionDetails ? "EXCEPTION " + JSON.stringify(r.result.exceptionDetails.exception?.description ?? r.result.exceptionDetails.text) : r.result?.result?.value;
};
const cookies = async () => ((await call("Storage.getCookies")).result?.cookies ?? []).map((c: any) => `${c.name}@${c.domain} expires ${c.expires > 0 ? new Date(c.expires * 1000).toISOString() : "session"}`);
const worker = `(async () => { const rs = await navigator.serviceWorker.getRegistrations(); const r = rs[0]; if (!r) return "no registration"; const s = await r.pushManager.getSubscription(); return JSON.stringify({ scope: r.scope, active: r.active && r.active.state, subscribed: !!s, shown: (await r.getNotifications()).map((n) => n.title + " / " + n.body + " / " + n.tag) }); })()`;
const scriptFetch = `(async () => { const p = await (await fetch("/mode")).text().catch(() => "/push/sw.js"); const r = await fetch(p.startsWith("/") ? p : "/push/sw.js", { cache: "no-store" }); return r.status + " " + r.headers.get("content-type") + " " + (await r.text()).slice(0, 60).replace(/\\s+/g, " "); })()`;
const update = `(async () => { const r = (await navigator.serviceWorker.getRegistrations())[0]; try { await r.update(); return "update resolved"; } catch (e) { return "update rejected: " + e; } })()`;

await sleep(4000);
console.log("1 first visit, title:", await ev("document.title"), "| cookies:", await cookies());
console.log("  page text:", await ev("document.body.innerText.slice(0, 160).replace(/\\s+/g, ' ')"));
// The warning page has one button that goes on to the site.
console.log("  click:", await ev(`(() => { const b = [...document.querySelectorAll("button, a")].find((x) => /visit site/i.test(x.textContent)); if (!b) return "no Visit Site button"; b.click(); return "clicked " + b.textContent.trim(); })()`));
await sleep(5000);
console.log("2 after the warning page, title:", await ev("document.title"), "| cookies:", await cookies());
console.log("  subscribe:", await ev(`(() => { const b = [...document.querySelectorAll("#buttons button")].find((x) => x.textContent.startsWith("Subscribe")); if (!b) return "no Subscribe button"; b.click(); return "clicked"; })()`));
for (let i = 0; i < 25; i++) { await sleep(2000); if ((await ev(`document.getElementById("title")?.textContent`)) !== "Turn notifications on") break; }
console.log("3 subscribed:", await ev(`document.getElementById("title").textContent + " | note: " + document.getElementById("note").textContent`), "| subId", await ev("subId"));
console.log("  worker:", await ev(worker));
console.log("  worker script with the cookie:", await ev(scriptFetch));
const shownCount = async () => JSON.parse(await ev(worker)).shown.length;
const waitShown = async (atLeast: number) => { for (let i = 0; i < 30 && (await shownCount()) < atLeast; i++) await sleep(2000); };
const send = (kind: string) => ev(`fetch("/send", { method: "POST", body: JSON.stringify({ id: subId, kind: ${JSON.stringify(kind)}, delay: 0, step: "cookie-driver" }) }).then((r) => r.status + " " + r.headers.get("content-type"))`);
console.log("4 send worker-shown A with the cookie:", await send("shown-a")); await waitShown(1);
console.log("  worker:", await ev(worker));
const subId = await ev("subId");

await call("Network.clearBrowserCookies", {}, sessionId);
console.log("5 cookie cleared | cookies:", await cookies());
console.log("  worker script without the cookie:", await ev(scriptFetch));
console.log("  worker update without the cookie:", await ev(update));
console.log("  worker:", await ev(worker));
// The page can no longer reach the probe through ngrok, so the probe is asked directly.
const direct = (kind: string) => fetch("http://127.0.0.1:8738/send", { method: "POST", body: JSON.stringify({ id: subId, kind, delay: 0, step: "cookie-driver-no-cookie" }) }).then((r) => r.text());
console.log("6 send worker-shown B (same tag) without the cookie:", await direct("shown-b")); await sleep(8000);
console.log("  worker:", await ev(worker));
console.log("  send declarative without the cookie:", await direct("attention-b")); await waitShown(2);
console.log("  worker:", await ev(worker));
console.log("7 reload without the cookie"); await ev("location.reload()"); await sleep(5000);
console.log("  title:", await ev("document.title"), "| text:", await ev("document.body.innerText.slice(0, 120).replace(/\\s+/g, ' ')"));
// A tapped notification arrives at an address with a fragment: does it survive the warning page?
await ev(`location.hash = "n=999"`);
console.log("8 warning page at:", await ev("location.href"), "| click:", await ev(`(() => { const b = [...document.querySelectorAll("button, a")].find((x) => /visit site/i.test(x.textContent)); if (!b) return "no Visit Site button"; b.click(); return "clicked"; })()`));
await sleep(5000);
console.log("  after it, title:", await ev("document.title"), "| address:", await ev("location.href"));
proc.kill(); process.exit(0);
