import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { Credential } from "../src/credential";
import { ASK_EVERY, type Browser, Pairing } from "../src/pairing";
import { BASE_POINT, BASE_POINT_TEXT, DOUBLED, known, settled } from "./keys";

type Answer = { result?: unknown } | null | Error;

/** A browser whose web monitor answers as the test says, in order. */
class Fake implements Browser {
  name = "Safari, iPhone";
  /** The keys it makes, in order; the last is made again and again. */
  keys: Credential[] = [known(BASE_POINT), known(DOUBLED)];
  readonly answers: Answer[] = [];
  /** Whether it can keep a key. */
  keeps = true;
  /** Every request, what was shown and what was kept, in order. */
  readonly noted: unknown[] = [];
  private waits: () => void = () => {};

  private note(...what: unknown[]) {
    this.noted.push(what);
  }

  /** Resolves once the check number is shown: a hash takes its time. */
  waiting(): Promise<void> {
    return new Promise((resolve) => {
      this.waits = resolve;
    });
  }

  async make() {
    this.note("make");
    return this.keys.length > 1 ? (this.keys.shift() as Credential) : this.keys[0];
  }

  async keep(credential: Credential) {
    if (!this.keeps) {
      throw new Error("no database");
    }
    this.note("keep", credential);
  }

  async post(path: string, body: Record<string, string>) {
    this.noted.push(["post", path, body]);
    const answer = this.answers.shift();
    if (answer === undefined) {
      throw new Error("the test has no answer for this request");
    }
    if (answer instanceof Error) {
      throw answer;
    }
    return answer;
  }

  show(state: { at: string }) {
    this.note("show", state);
    if (state.at === "waiting") {
      this.waits();
    }
  }

  paired(credential: Credential) {
    this.note("paired", credential);
  }

  /** What was noted since this was last asked. */
  since(): unknown[] {
    return this.noted.splice(0);
  }
}

const WAITING = { result: "waiting", started_by: null };
const KEY = { key: BASE_POINT_TEXT };
const ASKED = ["post", "/pair/status", KEY];
const entering = (said: string | null) => ["show", { at: "entering", said }];

/** A browser that entered `code` and now waits for approval. */
async function waiting(code = "7KQ2MZ4T") {
  const browser = new Fake();
  const pairing = new Pairing(browser);
  browser.answers.push(WAITING);
  const shown = browser.waiting();
  await pairing.enter(code);
  await shown;
  expect(browser.since()).toEqual([
    ["show", { at: "sending" }],
    ["make"],
    ["post", "/pair", { code, key: BASE_POINT_TEXT, name: "Safari, iPhone" }],
    ["show", { at: "waiting", check: "249 807", by: null }],
  ]);
  return { browser, pairing };
}

/** Lets `millis` pass, and what is due by then happen. */
async function after(millis: number) {
  jest.advanceTimersByTime(millis);
  await settled();
}

beforeEach(() => {
  jest.useFakeTimers();
});

afterEach(() => {
  jest.useRealTimers();
});

test("a browser enters the code with a new key, and shows the key's check number", async () => {
  const { browser } = await waiting("7kq2-mz4t");
  // Nothing is asked before two seconds have passed.
  await after(ASK_EVERY - 1);
  expect(browser.since()).toEqual([]);
});

test("it asks every two seconds, and is paired once its key is kept", async () => {
  const { browser } = await waiting();
  browser.answers.push({ result: "waiting" }, { result: "waiting" }, { result: "paired" });
  await after(ASK_EVERY - 1);
  expect(browser.since()).toEqual([]);
  await after(1);
  expect(browser.since()).toEqual([ASKED]);
  await after(ASK_EVERY - 1);
  expect(browser.since()).toEqual([]);
  await after(1);
  expect(browser.since()).toEqual([ASKED]);
  await after(ASK_EVERY);
  const key = known(BASE_POINT);
  expect(browser.since()).toEqual([ASKED, ["keep", key], ["paired", key]]);
  // A paired browser asks no more and enters nothing.
  await after(10 * ASK_EVERY);
  expect(browser.since()).toEqual([]);
});

test("a question that gets no answer is asked again", async () => {
  const { browser } = await waiting();
  browser.answers.push(new Error("offline"), { result: "waiting" });
  await after(ASK_EVERY);
  expect(browser.since()).toEqual([ASKED]);
  await after(ASK_EVERY);
  expect(browser.since()).toEqual([ASKED]);
});

test("a pairing that is over shows the boxes again, and why", async () => {
  for (const [answer, said] of [
    [{ result: "unanswered" }, "unanswered"],
    [{ result: "ended" }, "ended"],
    [{ result: "something new" }, "ended"],
    [{}, "ended"],
  ] as const) {
    const { browser, pairing } = await waiting();
    browser.answers.push(answer);
    await after(ASK_EVERY);
    expect(browser.since()).toEqual([ASKED, entering(said)]);
    await after(10 * ASK_EVERY);
    expect(browser.since()).toEqual([]);

    // The next code is entered with a new key.
    browser.answers.push({ result: "refused" });
    await pairing.enter("ABCDEFGH");
    const [, made, [, , { key }]] = browser.since() as [unknown, unknown, [0, 0, { key: string }]];
    expect(made).toEqual(["make"]);
    expect(key).not.toBe(BASE_POINT_TEXT);
  }
});

test("a browser that cannot keep its key is not paired", async () => {
  const { browser } = await waiting();
  browser.keeps = false;
  browser.answers.push({ result: "paired" });
  await after(ASK_EVERY);
  expect(browser.since()).toEqual([ASKED, entering("unkept")]);
});

test("a code that is refused shows the boxes again, and the next has a new key", async () => {
  for (const answer of [{ result: "refused" }, { result: "paired" }, {}]) {
    const browser = new Fake();
    const pairing = new Pairing(browser);
    browser.answers.push(answer, { result: "refused" });
    await pairing.enter("22222222");
    expect(browser.since().slice(3)).toEqual([entering("refused")]);
    await after(10 * ASK_EVERY);
    expect(browser.since()).toEqual([]);

    await pairing.enter("33333333");
    const [, made, [, , { key }]] = browser.since() as [unknown, unknown, [0, 0, { key: string }]];
    expect(made).toEqual(["make"]);
    expect(key).not.toBe(BASE_POINT_TEXT);
  }
});

test("a code whose answer is lost is entered again with the same key", async () => {
  const browser = new Fake();
  const pairing = new Pairing(browser);
  browser.answers.push(new Error("offline"), WAITING);
  await pairing.enter("7KQ2MZ4T");
  const sent = ["post", "/pair", { code: "7KQ2MZ4T", ...KEY, name: "Safari, iPhone" }];
  expect(browser.since()).toEqual([
    ["show", { at: "sending" }],
    ["make"],
    sent,
    entering("failed"),
  ]);

  const shown = browser.waiting();
  await pairing.enter("7KQ2MZ4T");
  await shown;
  expect(browser.since()).toEqual([
    ["show", { at: "sending" }],
    sent,
    ["show", { at: "waiting", check: "249 807", by: null }],
  ]);
});

test("a browser that can make no key says that it failed", async () => {
  const browser = new Fake();
  browser.make = () => Promise.reject(new Error("no WebCrypto"));
  await new Pairing(browser).enter("7KQ2MZ4T");
  expect(browser.since()).toEqual([["show", { at: "sending" }], entering("failed")]);
});

test("no second code is entered while one is on its way or waits for approval", async () => {
  const { browser, pairing } = await waiting();
  await pairing.enter("ABCDEFGH");
  expect(browser.since()).toEqual([]);

  const other = new Fake();
  const sending = new Pairing(other);
  other.answers.push({ result: "refused" });
  const first = sending.enter("22222222");
  await sending.enter("33333333");
  await first;
  expect(other.since().filter((note) => (note as string[])[0] === "post").length).toBe(1);
});

test("a page that is out of date sends its code once and shows nothing more", async () => {
  const browser = new Fake();
  const pairing = new Pairing(browser);
  browser.answers.push(null);
  await pairing.enter("7KQ2MZ4T");
  expect(browser.since()).toEqual([
    ["show", { at: "sending" }],
    ["make"],
    ["post", "/pair", { code: "7KQ2MZ4T", ...KEY, name: "Safari, iPhone" }],
  ]);
  await after(10 * ASK_EVERY);
  await pairing.enter("7KQ2MZ4T");
  expect(browser.since()).toEqual([]);
});

test("a page that goes out of date while it waits asks no more", async () => {
  const { browser } = await waiting();
  browser.answers.push(null);
  await after(ASK_EVERY);
  expect(browser.since()).toEqual([ASKED]);
  await after(10 * ASK_EVERY);
  expect(browser.since()).toEqual([]);
});

test("WSIGN-08: a browser that waits says where its approval is waited for, as the web monitor names it", async () => {
  for (const [started_by, by] of [
    ["Laptop", "Laptop"],
    // The name is text from another browser: it is cleaned as every name is.
    [" Desk\u001b[2J\u0007 ", "Desk[2J"],
    ["x".repeat(100), "x".repeat(64)],
    // A pairing that the serving machine started names no browser, and neither does anything that is no name.
    [null, null],
    ["", null],
    ["\u0000 ", null],
    [7, null],
    [undefined, null],
  ] as const) {
    const browser = new Fake();
    const pairing = new Pairing(browser);
    browser.answers.push({ result: "waiting", started_by } as Answer);
    const shown = browser.waiting();
    await pairing.enter("7KQ2MZ4T");
    await shown;
    expect(browser.since().at(-1)).toEqual(["show", { at: "waiting", check: "249 807", by }]);
  }
});
