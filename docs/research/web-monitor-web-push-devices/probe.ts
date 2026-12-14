// Throwaway probe for the Web Push device note. Run: bun probe.ts [port] [state-dir]
// Serves a page that subscribes a browser to Web Push, and sends it pushes on
// request: RFC 8291 encryption and RFC 8292 VAPID with node:crypto, no packages.
// Everything the server, the page and the service worker observe goes to
// <state-dir>/probe-log.jsonl. The state directory holds a VAPID private key
// and subscription secrets: keep it out of the repository.
// `bun probe.ts selftest` checks the encryption against RFC 8291 Appendix A.
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createCipheriv, createECDH, createHmac, createPrivateKey, randomBytes, sign } from "node:crypto";

const b64u = (b: Buffer) => b.toString("base64url");
const unb64u = (s: string) => Buffer.from(s, "base64url");
const hmac = (key: Buffer, data: Buffer) => createHmac("sha256", key).update(data).digest();

// RFC 8291 section 3.4 and RFC 8188: one aes128gcm record.
export function encrypt(plain: Buffer, uaPublic: Buffer, auth: Buffer, padTo = 0, fixed?: { asPrivate: Buffer; salt: Buffer }) {
  const ecdh = createECDH("prime256v1");
  if (fixed) ecdh.setPrivateKey(fixed.asPrivate);
  else ecdh.generateKeys();
  const asPublic = ecdh.getPublicKey();
  const salt = fixed?.salt ?? randomBytes(16);
  const shared = ecdh.computeSecret(uaPublic);
  const one = Buffer.from([1]);
  const ikm = hmac(hmac(auth, shared), Buffer.concat([Buffer.from("WebPush: info\0"), uaPublic, asPublic, one]));
  const prk = hmac(salt, ikm);
  const cek = hmac(prk, Buffer.concat([Buffer.from("Content-Encoding: aes128gcm\0"), one])).subarray(0, 16);
  const nonce = hmac(prk, Buffer.concat([Buffer.from("Content-Encoding: nonce\0"), one])).subarray(0, 12);
  const record = Buffer.concat([plain, Buffer.from([2]), Buffer.alloc(Math.max(0, padTo - plain.length))]);
  const cipher = createCipheriv("aes-128-gcm", cek, nonce);
  const sealed = Buffer.concat([cipher.update(record), cipher.final(), cipher.getAuthTag()]);
  const rs = Buffer.alloc(4);
  rs.writeUInt32BE(4096);
  return Buffer.concat([salt, rs, Buffer.from([asPublic.length]), asPublic, sealed]);
}

if (process.argv[2] === "selftest") {
  const body = encrypt(
    Buffer.from("When I grow up, I want to be a watermelon"),
    unb64u("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"),
    unb64u("BTBZMqHH6r4Tts7J_aSIgg"),
    0,
    { asPrivate: unb64u("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw"), salt: unb64u("DGv6ra1nlYgDCS1FRnbzlw") },
  );
  const want =
    "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";
  console.log(b64u(body) === want ? "selftest ok: matches RFC 8291 Appendix A" : `selftest FAILED\n got  ${b64u(body)}\n want ${want}`);
  process.exit(b64u(body) === want ? 0 : 1);
}

const port = Number(process.argv[2] ?? 8738);
const stateDir = process.argv[3] ?? "probe-state";
mkdirSync(stateDir, { recursive: true });
const logPath = `${stateDir}/probe-log.jsonl`;
const recent: string[] = [];
const log = (o: object) => {
  const line = JSON.stringify({ t: new Date().toISOString(), ...o });
  appendFileSync(logPath, line + "\n");
  recent.push(line);
  if (recent.length > 200) recent.shift();
  console.log(line);
};

// The VAPID key pair, kept across restarts so subscriptions stay usable.
const vapidPath = `${stateDir}/vapid.json`;
if (!existsSync(vapidPath)) {
  const e = createECDH("prime256v1");
  e.generateKeys();
  writeFileSync(vapidPath, JSON.stringify({ d: b64u(e.getPrivateKey()), pub: b64u(e.getPublicKey()) }), { mode: 0o600 });
}
const vapid = JSON.parse(readFileSync(vapidPath, "utf8")) as { d: string; pub: string };
const vapidPub = unb64u(vapid.pub);
const vapidKey = createPrivateKey({
  format: "jwk",
  key: { kty: "EC", crv: "P-256", d: vapid.d, x: b64u(vapidPub.subarray(1, 33)), y: b64u(vapidPub.subarray(33, 65)) },
});
const contact = process.env.PROBE_SUB ?? "https://example.com/";
function vapidHeader(endpoint: string) {
  const head = b64u(Buffer.from(JSON.stringify({ typ: "JWT", alg: "ES256" })));
  const claims = b64u(Buffer.from(JSON.stringify({ aud: new URL(endpoint).origin, exp: Math.floor(Date.now() / 1000) + 12 * 3600, sub: contact })));
  const sig = sign("sha256", Buffer.from(`${head}.${claims}`), { key: vapidKey, dsaEncoding: "ieee-p1363" });
  return `vapid t=${head}.${claims}.${b64u(sig)}, k=${vapid.pub}`;
}

type Sub = { id: number; kind: string; origin: string; ua: string; standalone: boolean; sub: { endpoint: string; keys: { p256dh: string; auth: string } } };
const subsPath = `${stateDir}/subs.json`;
const subs: Sub[] = existsSync(subsPath) ? JSON.parse(readFileSync(subsPath, "utf8")) : [];
const saveSubs = () => writeFileSync(subsPath, JSON.stringify(subs, null, 1), { mode: 0o600 });

// PROBE_SEQ sets where the numbering starts, so a restarted probe does not reuse a fragment number.
let sendSeq = Number(process.env.PROBE_SEQ ?? 0);
async function sendPush(s: Sub, o: { payload: string; label: string; ttl?: number; urgency?: string; topic?: string }) {
  const n = ++sendSeq;
  const body = encrypt(Buffer.from(o.payload), unb64u(s.sub.keys.p256dh), unb64u(s.sub.keys.auth), 1024);
  const headers: Record<string, string> = {
    TTL: String(o.ttl ?? 3600),
    Urgency: o.urgency ?? "high",
    "Content-Encoding": "aes128gcm",
    "Content-Type": "application/octet-stream",
    Authorization: vapidHeader(s.sub.endpoint),
  };
  if (o.topic) headers.Topic = o.topic;
  try {
    const r = await fetch(s.sub.endpoint, { method: "POST", headers, body, redirect: "manual" });
    log({ ev: "push-sent", n, sub: s.id, label: o.label, host: new URL(s.sub.endpoint).host, bytes: body.length, status: r.status, headers: Object.fromEntries(r.headers.entries()), body: (await r.text()).slice(0, 400) });
  } catch (e) {
    log({ ev: "push-error", n, sub: s.id, label: o.label, error: String(e) });
  }
}

// What each send button on the page asks for. `origin` is the page's own.
function payloadFor(kind: string, origin: string, n: number): { payload: string; label: string } {
  const decl = (title: string, body: string, tag: string) =>
    JSON.stringify({ web_push: 8030, notification: { title, body, tag, navigate: `${origin}/#n=${n}`, lang: "en", data: { n } } });
  switch (kind) {
    case "attention-a": return { label: kind, payload: decl("web • npm run dev", "Needs attention", "session-a") };
    case "succeeded-a": return { label: kind, payload: decl("web • npm run dev", "Succeeded", "session-a") };
    case "attention-b": return { label: kind, payload: decl("laptop: build • cargo test", "Needs attention", "session-b") };
    case "fixed": return { label: kind, payload: decl("A session needs attention", "", "session-c") };
    case "elsewhere": return { label: kind, payload: JSON.stringify({ web_push: 8030, notification: { title: "Cross-origin navigate", body: "Tap: where does it open?", tag: "x", navigate: "https://example.com/#forged" } }) };
    // Not declarative: the worker itself shows these, with the same tag, to measure replacement on that path.
    case "shown-a": return { label: kind, payload: JSON.stringify({ probe: "show", title: "worker • npm run dev", body: "Needs attention", tag: "session-w", navigate: `${origin}/#n=${n}` }) };
    case "shown-b": return { label: kind, payload: JSON.stringify({ probe: "show", title: "worker • npm run dev", body: "Succeeded", tag: "session-w", navigate: `${origin}/#n=${n}` }) };
    case "silent": return { label: kind, payload: JSON.stringify({ probe: "silent", n }) };
    default: return { label: "unknown", payload: decl("Probe", kind, "probe") };
  }
}

// The worker is registered from its own folder, which holds no page, as the
// decision has it. PROBE_SCOPE=root registers it at the root instead, to tell
// a failure of the folder scope from a failure of push.
const workerPath = process.env.PROBE_SCOPE === "root" ? "/sw.js" : "/push/sw.js";
const file = (name: string) => Bun.file(new URL(name, import.meta.url));
// A 1x1 PNG, so the manifest has an icon to offer.
const icon = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "base64");

Bun.serve({
  port,
  hostname: "127.0.0.1",
  idleTimeout: 0,
  async fetch(req) {
    const url = new URL(req.url);
    const headers = Object.fromEntries(req.headers.entries());
    const p = url.pathname;
    if (p === "/log") return new Response(recent.slice(-40).join("\n"), { headers: { "cache-control": "no-store" } });
    if (p === "/report") {
      log({ ev: "report", from: headers["user-agent"]?.slice(0, 60), body: JSON.parse(await req.text()) });
      return new Response("ok");
    }
    log({ ev: "http", method: req.method, path: p + url.search, headers });
    if (p === "/") return new Response(file("page.html"), { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
    if (p === "/mode") return new Response(workerPath, { headers: { "cache-control": "no-store" } });
    if (p === workerPath) return new Response(file("sw.js"), { headers: { "content-type": "text/javascript; charset=utf-8", "cache-control": "no-store" } });
    if (p === "/icon.png") return new Response(icon, { headers: { "content-type": "image/png" } });
    if (p === "/manifest.json")
      return Response.json({ name: "Push probe", short_name: "PushProbe", id: "/push-probe", display: "standalone", start_url: "/", icons: [{ src: "/icon.png", sizes: "1x1", type: "image/png" }] });
    if (p === "/vapid") return new Response(vapid.pub);
    if (p === "/subscribe" && req.method === "POST") {
      const b = await req.json();
      // A browser that reports a subscription it already told us about keeps its number.
      const known = subs.find((x) => x.sub.endpoint === b.sub.endpoint);
      if (known) {
        if (known.kind !== b.kind) log({ ev: "subscription-seen-again", id: known.id, was: known.kind, now: b.kind });
        return Response.json({ id: known.id });
      }
      const s: Sub = { id: subs.length + 1, kind: b.kind, origin: b.origin, ua: b.ua, standalone: b.standalone, sub: b.sub };
      subs.push(s);
      saveSubs();
      log({ ev: "subscribed", id: s.id, kind: s.kind, origin: s.origin, standalone: s.standalone, host: new URL(s.sub.endpoint).host, expirationTime: b.sub.expirationTime ?? null, ua: s.ua });
      return Response.json({ id: s.id });
    }
    if (p === "/send" && req.method === "POST") {
      const b = await req.json();
      const s = subs.find((x) => x.id === b.id);
      if (!s) return new Response("no such subscription", { status: 404 });
      log({ ev: "send-asked", sub: s.id, kind: b.kind, delay: b.delay, step: b.step });
      // The number in the fragment is taken when the push is sent, so each one differs.
      const at = (kind: string, seconds: number) =>
        setTimeout(() => sendPush(s, { ...payloadFor(kind, s.origin, sendSeq + 1), topic: b.topic }), seconds * 1000);
      const delay = b.delay ?? 0;
      if (b.kind === "penalty") {
        // Three pushes that show nothing, two seconds apart, then a visible one.
        at("silent", delay); at("silent", delay + 2); at("silent", delay + 4); at("fixed", delay + 6);
      } else at(b.kind, delay);
      return new Response("queued");
    }
    return new Response("not found", { status: 404 });
  },
});
log({ ev: "listening", port, stateDir, workerPath, vapidPublic: vapid.pub });
