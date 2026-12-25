import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { ANSWER, type Live, SILENCE, type Wire, begin } from "../src/connection";

/** A socket that notes what the page does with it. */
class Fake implements Wire {
  onmessage: Wire["onmessage"] = null;
  onclose: Wire["onclose"] = null;
  /** What was sent, `closed` and a close code, `lost`, and what was told. */
  readonly noted: unknown[] = [];
  /** What the page may ask of its connection. */
  live: Live | undefined;

  send(data: unknown) {
    this.noted.push(data);
  }

  close(code?: number) {
    this.noted.push(["closed", code]);
  }

  /** The web monitor sends `data`. */
  hears(data: unknown) {
    this.onmessage?.({ data });
  }

  /** What was noted since this was last asked. */
  since(): unknown[] {
    return this.noted.splice(0);
  }
}

/** How many times a connection was said to have been heard from. */
const heard = { count: 0 };

/** For how long nothing came, as the test says. */
const quiet = { millis: 0 };

/** A connection that has begun, on which terminal bytes may come when `showing`. */
function begun(showing = false): Fake {
  const wire = new Fake();
  wire.live = begin(wire, "hello", {
    told: (message) => wire.noted.push(message),
    bytes(data) {
      wire.noted.push(data);
      return showing;
    },
    heard: () => heard.count++,
    quiet: () => quiet.millis,
    lost: (code) => wire.noted.push(code === undefined ? "lost" : ["lost", code]),
  });
  expect(wire.since()).toEqual(["hello"]);
  return wire;
}

const PING = '{"type":"ping"}';

beforeEach(() => {
  jest.useFakeTimers();
  heard.count = 0;
  quiet.millis = 0;
});

afterEach(() => {
  jest.useRealTimers();
});

test("a state message is told, a ping is answered and a pong is not", () => {
  const wire = begun();
  const told = [
    { type: "monitor", starting: null, discovery_error: null, attention: 0 },
    { type: "show", restoration: 1, session: "0b7c", columns: 80, rows: 24 },
    { type: "input_discarded" },
  ];
  for (const message of told) {
    wire.hears(JSON.stringify(message));
    expect(wire.since()).toEqual([message]);
  }
  wire.hears(PING);
  expect(wire.since()).toEqual(['{"type":"pong"}']);
  wire.hears('{"type":"pong"}');
  expect(wire.since()).toEqual([]);
});

test("wloss_01: the web monitor is lost at 15 seconds of silence and not before", () => {
  expect(SILENCE).toBe(15_000);
  const wire = begun();
  jest.advanceTimersByTime(14_999);
  expect(wire.since()).toEqual([]);
  // Anything that comes counts, a pong too.
  wire.hears('{"type":"pong"}');
  jest.advanceTimersByTime(14_999);
  expect(wire.since()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(wire.since()).toEqual(["lost", ["closed", undefined]]);
  // It is over: nothing is told or answered, and it is lost once.
  wire.hears(PING);
  wire.onclose?.({});
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("a connection that is never heard from is lost at 15 seconds", () => {
  const wire = begun();
  jest.advanceTimersByTime(15_000);
  expect(wire.since()).toEqual(["lost", ["closed", undefined]]);
});

test("a socket that closes is lost at once and once", () => {
  const wire = begun();
  wire.hears(PING);
  wire.since();
  wire.onclose?.({});
  expect(wire.since()).toEqual(["lost"]);
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("wmsg_02: what is no message of the protocol closes with 4007, and nothing of it is told", () => {
  // The one that is too long is a message by all else.
  const long = JSON.stringify({ type: "notice", text: "a".repeat(65_536) });
  for (const data of ["", "{}", '{"type":"other"}', "null", '{"type":"monitor"}', long, new ArrayBuffer(65_537)]) {
    const wire = begun(true);
    wire.hears(data);
    expect(wire.since()).toEqual([["lost", 4007], ["closed", 4007]]);
    jest.advanceTimersByTime(60_000);
    expect(wire.since()).toEqual([]);
  }
});

test("a binary message is given as bytes, and closes with 4007 when none may come", () => {
  const wire = begun(true);
  jest.advanceTimersByTime(14_999);
  wire.hears(Uint8Array.of(123, 125).buffer);
  expect(wire.since()).toEqual([Uint8Array.of(123, 125)]);
  // It is a sign of life like any other.
  jest.advanceTimersByTime(14_999);
  expect(wire.since()).toEqual([]);

  const early = begun();
  early.hears(new ArrayBuffer(1));
  expect(early.since()).toEqual([Uint8Array.of(0), ["lost", 4007], ["closed", 4007]]);
});

test("wloss_02: everything that comes is said to have come, a ping and terminal bytes too, and nothing after the end", () => {
  const wire = begun(true);
  expect(heard.count).toBe(0);
  wire.hears(PING);
  wire.hears('{"type":"pong"}');
  wire.hears('{"type":"input_discarded"}');
  wire.hears(new ArrayBuffer(1));
  expect(heard.count).toBe(4);
  wire.onclose?.({});
  wire.hears(PING);
  expect(heard.count).toBe(4);
});

test("wloss_02: a socket that the web monitor closed is lost with the code it gave", () => {
  for (const code of [4001, 4002, 4004, 1006]) {
    const wire = begun();
    wire.onclose?.({ code });
    expect(wire.since()).toEqual([["lost", code]]);
  }
});

const ASKS = '{"type":"ping"}';
const PONG = '{"type":"pong"}';

test("wloss_08: a connection that is asked for a sign of life sends one ping, and stays when the pong comes", () => {
  expect(ANSWER).toBe(3000);
  const wire = begun(true);
  wire.live?.checks();
  expect(wire.since()).toEqual([ASKS]);
  // Asked again while it waits, it sends no other.
  jest.advanceTimersByTime(1500);
  wire.live?.checks();
  expect(wire.since()).toEqual([]);
  jest.advanceTimersByTime(1499);
  wire.hears(PONG);
  jest.advanceTimersByTime(14_999);
  expect(wire.since()).toEqual([]);
  // Asked another time, it sends another.
  wire.live?.checks();
  expect(wire.since()).toEqual([ASKS]);
});

test("wloss_08: a connection with no pong within 3 seconds is lost, whatever else came of it", () => {
  const wire = begun(true);
  wire.live?.checks();
  wire.since();
  // What was on its way before the page slept is no answer.
  wire.hears(new ArrayBuffer(1));
  wire.hears(PING);
  wire.since();
  jest.advanceTimersByTime(2999);
  expect(wire.since()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(wire.since()).toEqual(["lost", ["closed", undefined]]);
  wire.hears(PONG);
  wire.onclose?.({ code: 1006 });
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("wloss_08: a connection that was silent for 15 seconds is lost as soon as it is asked, and none before", () => {
  const wire = begun();
  quiet.millis = 14_999;
  wire.live?.checks();
  expect(wire.since()).toEqual([ASKS]);
  quiet.millis = 15_000;
  wire.live?.checks();
  expect(wire.since()).toEqual(["lost", ["closed", undefined]]);
  // The time for the pong is over with it.
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("a connection that is lost while it waits for its pong is lost once", () => {
  const wire = begun();
  wire.live?.checks();
  wire.since();
  wire.onclose?.({ code: 4001 });
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([["lost", 4001]]);
});
