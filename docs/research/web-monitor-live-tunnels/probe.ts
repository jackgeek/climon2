// Throwaway probe for the live-tunnel research note. Run: bun probe.ts [port] [log.jsonl]
// Records exactly what a tunnel delivers: request headers, WebSocket upgrade
// headers, and WebSocket lifetimes. Serves a page for the browser-side checks.
import { appendFileSync } from "node:fs";

const port = Number(process.argv[2] ?? 8737);
const logPath = process.argv[3] ?? "probe-log.jsonl";
const log = (o: object) => {
  const line = JSON.stringify({ t: new Date().toISOString(), ...o });
  appendFileSync(logPath, line + "\n");
  console.log(line);
};
const headersOf = (r: Request) => Object.fromEntries(r.headers.entries());
let wsSeq = 0;

Bun.serve({
  port,
  hostname: "127.0.0.1",
  idleTimeout: 0,
  async fetch(req, server) {
    const url = new URL(req.url);
    const headers = headersOf(req);
    const base = { method: req.method, path: url.pathname + url.search, headers };
    if (url.pathname === "/ws") {
      const id = ++wsSeq;
      log({ ev: "ws-upgrade", id, ...base });
      const ok = server.upgrade(req, { data: { id, headers, opened: Date.now(), mode: url.searchParams.get("mode") ?? "" } });
      return ok ? undefined : new Response("upgrade failed", { status: 400 });
    }
    if (url.pathname === "/report") {
      log({ ev: "report", ...base, body: await req.text() });
      return new Response("ok");
    }
    log({ ev: "http", ...base, body: req.method === "GET" ? undefined : await req.text() });
    if (url.pathname === "/echo")
      return Response.json({ url: req.url, method: req.method, headers }, { headers: { "access-control-allow-origin": "*" } });
    if (url.pathname === "/manifest.json")
      return Response.json({ name: "Tunnel probe", short_name: "Probe", display: "standalone", start_url: "/", icons: [] });
    if (url.pathname === "/" || url.pathname === "/hostile")
      return new Response(Bun.file(new URL(url.pathname === "/" ? "page.html" : "hostile.html", import.meta.url)), {
        headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
      });
    return new Response("not found", { status: 404 });
  },
  websocket: {
    idleTimeout: 0, // never close from our side: any close is the tunnel's or the client's
    sendPings: false, // no protocol pings from us either, so idle really is idle
    open(ws) {
      const d = ws.data as any;
      ws.send(JSON.stringify({ hello: true, id: d.id, upgradeHeaders: d.headers }));
    },
    message(ws, m) {
      ws.send(m);
    },
    close(ws, code, reason) {
      const d = ws.data as any;
      log({ ev: "ws-close", id: d.id, mode: d.mode, code, reason, seconds: (Date.now() - d.opened) / 1000 });
    },
  },
});
log({ ev: "listening", port });
