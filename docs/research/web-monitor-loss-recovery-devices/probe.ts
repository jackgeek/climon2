// Throwaway probe for the loss-and-recovery device note. Run: bun probe.ts <port> <state-dir>
// Serves a page that keeps one WebSocket, as the web view is decided to: the
// server sends `ping` every 5 seconds, the page answers `pong` from its message
// handler, and each side gives up after 15 seconds of receiving nothing.
// Everything the server sees, and every event the page reports, goes to
// <state-dir>/probe-log.jsonl. Keep the state directory out of the repository:
// the log holds tunnel addresses and user agents.
import { appendFileSync, mkdirSync } from "node:fs";

const port = Number(process.argv[2] ?? 8739);
const stateDir = process.argv[3];
if (!stateDir) throw new Error("usage: bun probe.ts <port> <state-dir>");
mkdirSync(stateDir, { recursive: true });
const logFile = `${stateDir}/probe-log.jsonl`;
const log = (o: object) => appendFileSync(logFile, JSON.stringify({ ...o, t: new Date().toISOString(), srv: Date.now() }) + "\n");

const PING_MS = 5000;
const SILENCE_MS = 15000;

type Data = { ctx: string; load: string; attempt: number; why: string; ua: string; host: string; origin: string };
type Conn = { id: number; ws: any; data: Data; lastRx: number; n: number; sent: Map<number, number>; pings: Timer };
const conns = new Map<any, Conn>();
let connSeq = 0;
// The highest event number logged for each browser context, so a resent event is logged once.
const logged = new Map<string, number>();

const file = (name: string) => Bun.file(new URL(name, import.meta.url));
// A 1x1 PNG, so the manifest has an icon to offer.
const icon = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "base64");
const html = { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" };
const away = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Away</title>
<body style="font:17px/1.4 system-ui,sans-serif;margin:12px"><h1>Away page</h1><p>Going back in a moment.</p>
<p><button style="font:inherit;padding:12px" onclick="history.back()">Go back now</button></p>
<script>setTimeout(() => history.back(), 1500);</script></body></html>`;

Bun.serve<Data, {}>({
  port,
  hostname: "127.0.0.1",
  idleTimeout: 0,
  fetch(req, server) {
    const url = new URL(req.url);
    const p = url.pathname;
    const h = (name: string) => (req.headers.get(name) ?? "").slice(0, 300);
    if (p === "/ws") {
      const q = (name: string) => (url.searchParams.get(name) ?? "").slice(0, 40);
      const data: Data = { ctx: q("ctx"), load: q("load"), attempt: Number(q("attempt")), why: q("why"), ua: h("user-agent"), host: h("host"), origin: h("origin") };
      return server.upgrade(req, { data }) ? undefined : new Response("upgrade failed", { status: 400 });
    }
    log({ ev: "http", method: req.method, path: p, host: h("host"), ua: h("user-agent") });
    if (p === "/") return new Response(file("page.html"), { headers: html });
    if (p === "/away") return new Response(away, { headers: html });
    if (p === "/icon.png") return new Response(icon, { headers: { "content-type": "image/png" } });
    if (p === "/manifest.json")
      return Response.json({ name: "Loss probe", short_name: "LossProbe", id: "/loss-probe", display: "standalone", start_url: "/", icons: [{ src: "/icon.png", sizes: "1x1", type: "image/png" }] });
    return new Response("not found", { status: 404 });
  },
  websocket: {
    sendPings: false, // protocol-level pings are not used; only the messages below count
    idleTimeout: 120,
    maxPayloadLength: 256 * 1024,
    open(ws) {
      const c: Conn = { id: ++connSeq, ws, data: ws.data, lastRx: Date.now(), n: 0, sent: new Map(), pings: undefined as any };
      conns.set(ws, c);
      log({ ev: "ws-open", conn: c.id, ...ws.data });
      ws.send(JSON.stringify({ t: "hello", conn: c.id }));
      c.pings = setInterval(() => {
        c.sent.set(++c.n, Date.now());
        ws.send(JSON.stringify({ t: "ping", n: c.n }));
      }, PING_MS);
    },
    message(ws, raw) {
      const c = conns.get(ws);
      if (!c) return;
      const now = Date.now();
      c.lastRx = now;
      let m: any;
      try { m = JSON.parse(String(raw)); } catch { return; }
      if (m.t === "pong") {
        // `skew` is the server's clock less the page's, plus the time the answer took to arrive.
        log({ ev: "pong", conn: c.id, n: m.n, ms: now - (c.sent.get(m.n) ?? now), vis: m.vis, skew: now - m.w });
        c.sent.delete(m.n);
      } else if (m.t === "ping") {
        ws.send(JSON.stringify({ t: "pong", n: m.n }));
        log({ ev: "page-ping", conn: c.id, n: m.n });
      } else if (m.t === "ev" && Array.isArray(m.events)) {
        const ctx = String(m.ctx).slice(0, 40);
        let upto = logged.get(ctx) ?? 0;
        for (const e of m.events.slice(0, 500)) {
          if (!(e.seq > upto)) continue;
          upto = e.seq;
          log({ ev: "page", conn: c.id, ctx, where: m.where, ...e });
        }
        logged.set(ctx, upto);
        ws.send(JSON.stringify({ t: "ack", upto }));
      }
    },
    close(ws, code, reason) {
      const c = conns.get(ws);
      if (!c) return;
      clearInterval(c.pings);
      conns.delete(ws);
      log({ ev: "ws-close", conn: c.id, code, reason, silentMs: Date.now() - c.lastRx, unanswered: c.sent.size });
    },
  },
});

// The server's side of the heartbeat: 15 seconds of nothing received and the connection is closed.
setInterval(() => {
  const now = Date.now();
  for (const c of conns.values()) {
    if (now - c.lastRx <= SILENCE_MS) continue;
    log({ ev: "server-gave-up", conn: c.id, silentMs: now - c.lastRx });
    clearInterval(c.pings);
    c.ws.close(4001, "silent");
  }
}, 1000);

log({ ev: "listening", port, stateDir });
console.log(`loss probe on http://localhost:${port}, log in ${logFile}`);
