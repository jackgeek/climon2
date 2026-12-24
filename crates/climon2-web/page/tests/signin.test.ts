import { expect, test } from "bun:test";
import type { Attempt } from "../src/attempts";
import { base64url, unbase64url } from "../src/bytes";
import type { Live, Wire } from "../src/connection";
import { type Credential, made, signInBytes } from "../src/credential";
import { type Socket as Given, type Page, answer, enter, start } from "../src/signin";
import { BASE_POINT, bytes, known, settled } from "./keys";

/** A socket that notes what the page does with it. */
class Socket implements Given {
  binaryType: BinaryType = "blob";
  onopen: Given["onopen"] = null;
  onmessage: Given["onmessage"] = null;
  onclose: Given["onclose"] = null;
  /** What was sent, and `closed` with a close code. */
  readonly noted: unknown[] = [];

  /** Called at the next `send`. */
  private waiting: () => void = () => {};

  send(data: unknown) {
    this.noted.push(data);
    this.waiting();
  }

  /** Resolves once something more is sent: signing takes its time. */
  sends(): Promise<void> {
    return new Promise((resolve) => {
      this.waiting = resolve;
    });
  }

  close(code?: number) {
    this.noted.push(["closed", code]);
  }

  /** The web monitor accepts the socket. */
  opens() {
    this.onopen?.call(null as never, {} as Event);
  }

  /** The web monitor sends `data`. */
  hears(data: string) {
    this.onmessage?.call(null as never, { data } as MessageEvent);
  }

  /** The socket closes with `code`. */
  closes(code: number) {
    this.onclose?.call(null as never, { code } as CloseEvent);
  }
}

const NONCE = bytes("ab".repeat(32));
const CHALLENGE = JSON.stringify({ type: "challenge", nonce: base64url(NONCE) });

/** A socket that is to sign in, and what came of it, in order. */
function signing() {
  const socket = new Socket();
  const came: unknown[] = [];
  let wire: Wire | undefined;
  const abandon = answer(socket, async (nonce) => `signed ${base64url(nonce)}`, {
    opened: () => came.push("opened"),
    answered(given) {
      wire = given;
      came.push("answered");
    },
    accepted: () => came.push("accepted"),
    refused: () => came.push("refused"),
    outOfDate: () => came.push("out of date"),
    ended: (code) => came.push(["ended", code]),
  });
  return { socket, came, wire: () => wire as Wire, abandon };
}

test("the challenge is answered with its nonce, and the socket is then a web view's", async () => {
  const { socket, came, wire } = signing();
  expect(socket.noted).toEqual([]);
  socket.opens();
  expect(came.splice(0)).toEqual(["opened"]);
  socket.hears(CHALLENGE);
  expect(came).toEqual([]);
  await settled();
  expect(socket.noted).toEqual([`signed ${base64url(NONCE)}`]);
  expect(came).toEqual(["answered"]);

  // What comes next is heard on the wire, and what the wire sends is the
  // socket's. The first thing that comes shows that the answer was good.
  const heard: unknown[] = [];
  wire().onmessage = ({ data }) => heard.push(data, [...came]);
  socket.hears("news");
  socket.hears("more");
  expect(heard).toEqual(["news", ["answered", "accepted"], "more", ["answered", "accepted"]]);
  wire().send("hello");
  expect(socket.noted.slice(1)).toEqual(["hello"]);

  // The wire hears of the end first.
  wire().onclose = ({ code }) => came.push(["wire", code]);
  socket.closes(1006);
  expect(came.slice(2)).toEqual([["wire", 1006], ["ended", 1006]]);
  expect([socket.onopen, socket.onmessage, socket.onclose]).toEqual([null, null, null]);
});

test("wloss_08: a socket that the page closes is over at once, and says nothing when it closes later", async () => {
  const { socket, came, wire } = signing();
  socket.hears(CHALLENGE);
  await settled();
  const heard: unknown[] = [];
  wire().onmessage = ({ data }) => heard.push(data);
  wire().close(4007);
  expect(socket.noted.slice(1)).toEqual([["closed", 4007]]);
  expect(came).toEqual(["answered", ["ended", 4007]]);
  socket.hears("late");
  socket.closes(4003);
  expect(heard).toEqual([]);
  expect(came.length).toBe(2);
  expect([socket.onopen, socket.onmessage, socket.onclose]).toEqual([null, null, null]);
});

test("wloss_08: an attempt that is abandoned closes its socket, ends its web view's part and says nothing more", async () => {
  const early = signing();
  early.abandon();
  expect(early.socket.noted).toEqual([["closed", undefined]]);
  early.socket.closes(4003);
  early.socket.hears(CHALLENGE);
  await settled();
  expect(early.came).toEqual([]);
  expect(early.socket.noted.length).toBe(1);

  const late = signing();
  late.socket.hears(CHALLENGE);
  await settled();
  late.wire().onclose = (event) => late.came.push(["wire", event]);
  late.abandon();
  // Once is enough, and what is over cannot be abandoned.
  late.abandon();
  expect(late.came).toEqual(["answered", ["wire", {}]]);
  expect(late.socket.noted.slice(1)).toEqual([["closed", undefined]]);
});

test("wloss_08: a socket that is over while the page signs is sent no signature", async () => {
  for (const ends of [
    (one: ReturnType<typeof signing>) => one.abandon(),
    (one: ReturnType<typeof signing>) => one.socket.closes(1006),
  ]) {
    const one = signing();
    one.socket.hears(CHALLENGE);
    ends(one);
    await settled();
    expect(one.came).not.toContain("answered");
    expect(one.socket.noted.filter((sent) => `${sent}`.startsWith("signed"))).toEqual([]);
    expect(one.socket.onmessage).toBeNull();
  }
});

test("the socket itself is told to give terminal bytes as a buffer", () => {
  // Without it they come as a `Blob`, which looks like no bytes at all.
  expect(signing().socket.binaryType).toBe("arraybuffer");
});

test("a message is not heard as a second challenge, nor before the wire listens", async () => {
  const { socket, came } = signing();
  socket.hears(CHALLENGE);
  socket.hears(CHALLENGE);
  await settled();
  expect(socket.noted).toEqual([`signed ${base64url(NONCE)}`]);
  expect(came).toEqual(["answered"]);
});

test("a browser that is not paired is refused, before its answer or after", async () => {
  const early = signing();
  early.socket.closes(4003);
  expect(early.came).toEqual(["refused"]);

  const late = signing();
  late.socket.hears(CHALLENGE);
  await settled();
  const closed: unknown[] = [];
  late.wire().onclose = (event) => closed.push(event.code);
  late.socket.closes(4003);
  // The web view's end of the socket hears of the close first.
  expect(closed).toEqual([4003]);
  expect(late.came).toEqual(["answered", "refused"]);
});

test("a page of another build is told so, and is not refused", () => {
  const { socket, came } = signing();
  socket.closes(4000);
  expect(came).toEqual(["out of date"]);
});

test("a socket that closes for another reason is over, and refuses nobody", () => {
  for (const code of [1000, 1006, 3999, 4001, 4002, 4004]) {
    const { socket, came } = signing();
    socket.closes(code);
    expect(came).toEqual([["ended", code]]);
  }
});

test("a first message that is no challenge closes the socket", async () => {
  for (const data of [
    "",
    "{",
    "null",
    '{"type":"sessions"}',
    '{"type":"challenge"}',
    '{"type":"challenge","nonce":"+"}',
    JSON.stringify({ type: "sign_in", nonce: base64url(NONCE) }),
  ]) {
    const { socket, came } = signing();
    socket.hears(data);
    await settled();
    expect(socket.noted).toEqual([["closed", 4007]]);
    expect(came).toEqual([["ended", 4007]]);
  }
});

const LIVE: Live = { checks() {} };

/** A page with the key `kept`, which notes what it is told to show, and makes each attempt once. */
function page(kept: () => Promise<Credential | undefined>) {
  const sockets: Socket[] = [];
  const shown: unknown[] = [];
  const progress: unknown[] = [];
  const attempts: Attempt[] = [];
  const page: Page = {
    kept,
    connect() {
      sockets.push(new Socket());
      return sockets[sockets.length - 1];
    },
    address: "http://localhost:7280",
    pair: (refused) => shown.push(refused ? "pair, refused" : "pair"),
    match: () => shown.push("match"),
    differ: () => shown.push("differ"),
    view(wire, asked) {
      shown.push(["view", wire, asked]);
      return LIVE;
    },
    connects(attempt) {
      attempts.push(attempt);
      attempt({
        opened: () => progress.push("opened"),
        connected: (live) => progress.push(["connected", live]),
        ended: (code) => progress.push(["ended", code]),
        stopped: () => {
          progress.push("stopped");
          shown.push("stopped");
        },
      }, false);
    },
  };
  return { page, sockets, shown, progress, attempts };
}

/** Whether `sent` is a `sign_in` of `credential` for `nonce` at the page's address. */
async function signs(sent: string, credential: Credential, nonce: Uint8Array): Promise<boolean> {
  const { key, signature } = JSON.parse(sent);
  expect(key).toBe(base64url(credential.publicKey));
  const verifying = await crypto.subtle.importKey(
    "raw",
    credential.publicKey,
    { name: "ECDSA", namedCurve: "P-256" },
    true,
    ["verify"],
  );
  const signed = signInBytes(nonce, credential.publicKey, "http://localhost:7280");
  const algorithm = { name: "ECDSA", hash: "SHA-256" };
  return crypto.subtle.verify(algorithm, verifying, unbase64url(signature), signed);
}

test("a browser that kept a key signs in with it at the page's address", async () => {
  const credential = await made();
  const { page: opened, sockets, shown, progress } = page(async () => credential);
  await start(opened);
  expect(shown).toEqual([]);
  sockets[0].opens();
  expect(progress).toEqual(["opened"]);
  expect(sockets.length).toBe(1);
  sockets[0].hears(CHALLENGE);
  await sockets[0].sends();
  await settled();

  expect(await signs(sockets[0].noted[0] as string, credential, NONCE)).toBe(true);

  // The web monitor's challenge says that the builds match. The web view
  // gets the wire, and a refusal brings the pairing page.
  expect(shown.length).toBe(2);
  expect(shown[0]).toBe("match");
  const [, wire] = shown[1] as [string, Wire];
  wire.send("hello");
  expect(sockets[0].noted[1]).toBe("hello");
  // It is connected once the web monitor has told it something.
  expect(progress.length).toBe(1);
  sockets[0].hears("news");
  expect(progress.slice(1)).toEqual([["connected", LIVE]]);
  sockets[0].closes(4003);
  // The page tries no more, and then says that the browser is paired no longer.
  expect(shown.slice(2)).toEqual(["stopped", "pair, refused"]);
});

test("a kept key that the web monitor refuses brings the pairing page, which says so", async () => {
  let asked = 0;
  const { page: opened, sockets, shown } = page(async () => {
    asked += 1;
    return known(BASE_POINT);
  });
  await start(opened);
  sockets[0].closes(4003);
  expect(shown).toEqual(["stopped", "pair, refused"]);
  // It does not try again by itself, and the key is left where it was kept.
  expect(sockets.length).toBe(1);
  expect(asked).toBe(1);
});

test("a page whose sign-in is closed for its build is out of date, and shows nothing", async () => {
  const { page: opened, sockets, shown } = page(async () => known(BASE_POINT));
  await start(opened);
  sockets[0].closes(4000);
  expect(shown).toEqual(["stopped", "differ"]);
  expect(sockets.length).toBe(1);
});

test("a browser that kept no key, or cannot say, is shown the pairing page", async () => {
  for (const kept of [async () => undefined, () => Promise.reject(new Error("no database"))]) {
    const { page: opened, sockets, shown } = page(kept);
    await start(opened);
    expect(shown).toEqual(["pair"]);
    expect(sockets).toEqual([]);
  }
});

test("a browser signs in with the credential it is given", async () => {
  const credential = await made();
  const { page: opened, sockets, shown } = page(async () => undefined);
  enter(opened, credential);
  sockets[0].hears(CHALLENGE);
  await sockets[0].sends();
  await settled();
  expect(JSON.parse(sockets[0].noted[0] as string).key).toBe(base64url(credential.publicKey));
  expect(shown.length).toBe(2);
  expect(shown[1]).toEqual(["view", expect.anything(), false]);
});

test("wloss_06: each attempt signs a challenge of its own on a socket of its own, with the same key", async () => {
  const credential = await made();
  const { page: opened, sockets, shown, attempts, progress } = page(async () => credential);
  await start(opened);
  sockets[0].closes(1006);
  expect(progress).toEqual([["ended", 1006]]);
  expect(shown).toEqual([]);
  attempts[0]({ opened() {}, connected() {}, ended() {}, stopped() {} }, true);
  expect(sockets.length).toBe(2);
  const other = bytes("cd".repeat(32));
  sockets[1].hears(JSON.stringify({ type: "challenge", nonce: base64url(other) }));
  await sockets[1].sends();
  await settled();
  expect(await signs(sockets[1].noted[0] as string, credential, other)).toBe(true);
  expect(sockets[0].noted).toEqual([]);
  // The web view is told that the user asked for this one.
  expect(shown.at(-1)).toEqual(["view", expect.anything(), true]);
});
