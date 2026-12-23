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

function begun(): Fake {
  const wire = new Fake();
  begin(wire, "hello", {
    told: (message) => wire.noted.push(message),
    lost: () => wire.noted.push("lost"),
  });
  expect(wire.since()).toEqual(["hello"]);
  return wire;
}

const PING = '{"type":"ping"}';

beforeEach(() => {
  jest.useFakeTimers();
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
  for (const data of ["", "{}", '{"type":"other"}', "null", new ArrayBuffer(1)]) {
    const wire = begun();
    wire.hears(data);
    expect(wire.since()).toEqual([["closed", 4007], "lost"]);
    jest.advanceTimersByTime(60_000);
    expect(wire.since()).toEqual([]);
  }
});
