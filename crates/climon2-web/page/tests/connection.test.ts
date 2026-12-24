import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { SILENCE, type Wire, begin } from "../src/connection";

/** A socket that notes what the page does with it. */
class Fake implements Wire {
  onmessage: Wire["onmessage"] = null;
  onclose: Wire["onclose"] = null;
  /** What was sent, `closed` and a close code, `lost`, and what was told. */
  readonly noted: unknown[] = [];

  send(data: unknown) {
    this.noted.push(data);
  }

  close(code?: number) {
    this.noted.push(["closed", code]);
  }

  /** The web monitor sends `data`. */
  hears(data: unknown) {
    this.onmessage?.call(null as never, { data } as MessageEvent);
  }

  /** What was noted since this was last asked. */
  since(): unknown[] {
    return this.noted.splice(0);
  }
}

/** How many times a connection was said to have been heard from. */
const heard = { count: 0 };

/** A connection that has begun, on which terminal bytes may come when `showing`. */
function begun(showing = false): Fake {
  const wire = new Fake();
  begin(wire, "hello", {
    told: (message) => wire.noted.push(message),
    bytes(data) {
      wire.noted.push(data);
      return showing;
    },
    heard: () => heard.count++,
    lost: (code) => wire.noted.push(code === undefined ? "lost" : ["lost", code]),
  });
  expect(wire.since()).toEqual(["hello"]);
  return wire;
}

const PING = '{"type":"ping"}';

beforeEach(() => {
  jest.useFakeTimers();
  heard.count = 0;
});

afterEach(() => {
  jest.useRealTimers();
});

test("a state message is told, a ping is answered and a pong is not", () => {
  const wire = begun();
  const told = [
    "setup",
    "monitor",
    "sessions",
    "selection",
    "show",
    "result",
    "part_ack",
    "input_discarded",
    "preferences",
    "browsers",
    "pairing",
    "notice",
  ];
  for (const type of told) {
    wire.hears(JSON.stringify({ type }));
    expect(wire.since()).toEqual([{ type }]);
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
  expect(wire.since()).toEqual([["closed", undefined], "lost"]);
  // It is over: nothing is told or answered, and it is lost once.
  wire.hears(PING);
  wire.onclose?.call(null as never, {} as CloseEvent);
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("a connection that is never heard from is lost at 15 seconds", () => {
  const wire = begun();
  jest.advanceTimersByTime(15_000);
  expect(wire.since()).toEqual([["closed", undefined], "lost"]);
});

test("a socket that closes is lost at once and once", () => {
  const wire = begun();
  wire.hears(PING);
  wire.since();
  wire.onclose?.call(null as never, {} as CloseEvent);
  expect(wire.since()).toEqual(["lost"]);
  jest.advanceTimersByTime(60_000);
  expect(wire.since()).toEqual([]);
});

test("what is no message of the protocol closes with 4007", () => {
  for (const data of ["", "{}", '{"type":"other"}', "null"]) {
    const wire = begun();
    wire.hears(data);
    expect(wire.since()).toEqual([["closed", 4007], "lost"]);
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
  expect(early.since()).toEqual([Uint8Array.of(0), ["closed", 4007], "lost"]);
});

test("wloss_02: everything that comes is said to have come, a ping and terminal bytes too, and nothing after the end", () => {
  const wire = begun(true);
  expect(heard.count).toBe(0);
  wire.hears(PING);
  wire.hears('{"type":"pong"}');
  wire.hears('{"type":"monitor"}');
  wire.hears(new ArrayBuffer(1));
  expect(heard.count).toBe(4);
  wire.onclose?.call(null as never, {} as CloseEvent);
  wire.hears(PING);
  expect(heard.count).toBe(4);
});

test("wloss_02: a socket that the web monitor closed is lost with the code it gave", () => {
  for (const code of [4001, 4002, 4004, 1006]) {
    const wire = begun();
    wire.onclose?.call(null as never, { code } as CloseEvent);
    expect(wire.since()).toEqual([["lost", code]]);
  }
});
