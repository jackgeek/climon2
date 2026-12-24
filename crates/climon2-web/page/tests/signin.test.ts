import { expect, test } from "bun:test";
import { base64url, unbase64url } from "../src/bytes";
import type { Socket as Given, Wire } from "../src/connection";
import { type Credential, made, signInBytes } from "../src/credential";
import { type Page, answer, enter, start } from "../src/signin";
import { BASE_POINT, bytes, known, settled } from "./keys";

/** A socket that notes what the page does with it. */
class Socket implements Given {
  binaryType: BinaryType = "blob";
  onmessage: Wire["onmessage"] = null;
  onclose: Wire["onclose"] = null;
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
  answer(socket, async (nonce) => `signed ${base64url(nonce)}`, {
    answered(given) {
      wire = given;
      came.push("answered");
    },
    refused: () => came.push("refused"),
    outOfDate: () => came.push("out of date"),
  });
  return { socket, came, wire: () => wire as Wire };
}

test("the challenge is answered with its nonce, and the socket is then a web view's", async () => {
  const { socket, came, wire } = signing();
  expect(socket.noted).toEqual([]);
  socket.hears(CHALLENGE);
  expect(came).toEqual([]);
  await settled();
  expect(socket.noted).toEqual([`signed ${base64url(NONCE)}`]);
  expect(came).toEqual(["answered"]);

  // What comes next is heard on the wire, and what the wire sends and
  // closes is the socket's.
  const heard: unknown[] = [];
  wire().onmessage = function (this: unknown, event) {
    heard.push(event.data, this === socket);
  };
  socket.hears("news");
  expect(heard).toEqual(["news", true]);
  wire().send("hello");
  wire().close(4007);
  expect(socket.noted.slice(1)).toEqual(["hello", ["closed", 4007]]);

  wire().onclose = function (this: unknown, event) {
    heard.push(`closed ${event.code}`, this === socket);
  };
  socket.closes(1006);
  expect(heard.slice(2)).toEqual(["closed 1006", true]);
  expect(came).toEqual(["answered"]);
  expect(socket.onmessage).toBeNull();
  expect(socket.onclose).toBeNull();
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
  const closed: number[] = [];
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

test("a socket that closes for another reason refuses nobody", () => {
  for (const code of [1000, 1006, 3999, 4001, 4002, 4004]) {
    const { socket, came } = signing();
    socket.closes(code);
    expect(came).toEqual([]);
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
    expect(came).toEqual([]);
  }
});

/** A page with the key `kept`, which notes what it is told to show. */
function page(kept: () => Promise<Credential | undefined>) {
  const sockets: Socket[] = [];
  const shown: unknown[] = [];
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
    view: (wire) => shown.push(["view", wire]),
  };
  return { page, sockets, shown };
}

test("a browser that kept a key signs in with it at the page's address", async () => {
  const credential = await made();
  const { page: opened, sockets, shown } = page(async () => credential);
  await start(opened);
  expect(shown).toEqual([]);
  expect(sockets.length).toBe(1);
  sockets[0].hears(CHALLENGE);
  await sockets[0].sends();
  await settled();

  const [sent] = sockets[0].noted as string[];
  const { key, signature } = JSON.parse(sent);
  expect(key).toBe(base64url(credential.publicKey));
  const verifying = await crypto.subtle.importKey(
    "raw",
    credential.publicKey,
    { name: "ECDSA", namedCurve: "P-256" },
    true,
    ["verify"],
  );
  const signed = signInBytes(NONCE, credential.publicKey, "http://localhost:7280");
  const checks = await crypto.subtle.verify(
    { name: "ECDSA", hash: "SHA-256" },
    verifying,
    unbase64url(signature),
    signed,
  );
  expect(checks).toBe(true);

  // The web monitor's challenge says that the builds match. The web view
  // gets the wire, and a refusal brings the pairing page.
  expect(shown.length).toBe(2);
  expect(shown[0]).toBe("match");
  const [, wire] = shown[1] as [string, Wire];
  wire.send("hello");
  expect(sockets[0].noted[1]).toBe("hello");
  sockets[0].closes(4003);
  // The page says that the browser is paired no longer.
  expect(shown.slice(2)).toEqual(["pair, refused"]);
});

test("a kept key that the web monitor refuses brings the pairing page, which says so", async () => {
  let asked = 0;
  const { page: opened, sockets, shown } = page(async () => {
    asked += 1;
    return known(BASE_POINT);
  });
  await start(opened);
  sockets[0].closes(4003);
  expect(shown).toEqual(["pair, refused"]);
  // It does not try again by itself, and the key is left where it was kept.
  expect(sockets.length).toBe(1);
  expect(asked).toBe(1);
});

test("a page whose sign-in is closed for its build is out of date, and shows nothing", async () => {
  const { page: opened, sockets, shown } = page(async () => known(BASE_POINT));
  await start(opened);
  sockets[0].closes(4000);
  expect(shown).toEqual(["differ"]);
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
  expect(shown[1]).toEqual(["view", expect.anything()]);
});
