// When the page says that its user did something that sends nothing else
// (web view protocol, `acted`), in the page's logic. Each expectation is
// written from that page of the protocol and from README.md, "How many web
// views", which says what counts as a use without it. The timers are Bun's
// fake ones, and the clock is the test's.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Acts, hears } from "../src/acted";

beforeEach(() => jest.useFakeTimers());
afterEach(() => {
  jest.clearAllTimers();
  jest.useRealTimers();
});

const ACTED = { type: "acted" };

/** The acts on a connection that is `there`, the clock they read, and what they had sent. */
function acting(there = true) {
  const state = { there, at: 1_000_000 };
  const sent: unknown[] = [];
  const acts: Acts = new Acts(
    () => state.at,
    (message) => {
      if (state.there) {
        sent.push(JSON.parse(message));
        acts.sent(message);
      }
    },
  );
  return { state, acts, sent: () => sent.splice(0) };
}

test("the first act is said at once, and another not before 10 seconds have passed", () => {
  const { state, acts, sent } = acting();
  acts.acted();
  expect(sent()).toEqual([ACTED]);
  acts.acted();
  state.at += 9_999;
  acts.acted();
  expect(sent()).toEqual([]);
  state.at += 1;
  acts.acted();
  acts.acted();
  expect(sent()).toEqual([ACTED]);
});

test("what counts as a use without it stands for the acts of the next 10 seconds", () => {
  const uses = [Uint8Array.of(0, 0, 0, 1, 0, 0x61), '{"type":"session_select","id":1,"session":"a"}', '{"type":"part","id":1}'];
  for (const use of uses) {
    const { state, acts, sent } = acting();
    acts.sent(use);
    state.at += 9_999;
    acts.acted();
    expect(sent()).toEqual([]);
    state.at += 1;
    acts.acted();
    expect(sent()).toEqual([ACTED]);
  }
});

test("what the page sends by itself is no use, and an act after it is said", () => {
  for (const type of ["ack", "part_ack", "policy_violation", "report", "toast_blocked", "toast_shown"]) {
    const { acts, sent } = acting();
    acts.sent(JSON.stringify({ type }));
    acts.acted();
    expect(sent(), type).toEqual([ACTED]);
  }
});

test("an act while the connection is lost is neither sent nor counted", () => {
  const { state, acts, sent } = acting(false);
  acts.acted();
  expect(sent()).toEqual([]);
  state.there = true;
  acts.acted();
  expect(sent()).toEqual([ACTED]);
});

/** `page` as the document, and how often each of two connections was told of an act. */
function listened(page = new EventTarget()) {
  const told = [0, 0];
  const connections = told.map((_, at) => ({ acted: () => void (told[at] += 1) }));
  const state: { link: (typeof connections)[number] | undefined } = { link: connections[0] };
  const closed = new AbortController();
  hears(page, () => state.link, closed.signal);
  return { page, told, connections, state, closed };
}

const event = (type: string, key?: string) => Object.assign(new Event(type), { key });

test("a click, a press that ends, a turned wheel and a key are acts, each told once all that hear it are done", () => {
  for (const type of ["click", "pointerup", "pointercancel", "wheel", "keyup"]) {
    const { page, told } = listened();
    page.dispatchEvent(event(type, type === "keyup" ? "PageUp" : undefined));
    expect(told, type).toEqual([0, 0]);
    jest.advanceTimersByTime(0);
    expect(told, type).toEqual([1, 0]);
  }
});

test("what is no act is not told: a pointer that moves, a scroll, a new size and a key that types nothing by itself", () => {
  const { page, told } = listened();
  for (const type of ["pointermove", "mousemove", "scroll", "resize", "focusin", "visibilitychange"]) {
    page.dispatchEvent(event(type));
  }
  for (const key of ["Shift", "Control", "Alt", "Meta"]) {
    page.dispatchEvent(event("keyup", key));
  }
  jest.advanceTimersByTime(1000);
  expect(told).toEqual([0, 0]);
});

test("an act is of the connection it was made on, and of none where there is none", () => {
  const { page, told, connections, state, closed } = listened();
  page.dispatchEvent(event("click"));
  state.link = connections[1];
  jest.advanceTimersByTime(0);
  expect(told).toEqual([1, 0]);
  state.link = undefined;
  page.dispatchEvent(event("click"));
  state.link = connections[1];
  jest.advanceTimersByTime(0);
  expect(told).toEqual([1, 0]);
  closed.abort();
  page.dispatchEvent(event("click"));
  jest.advanceTimersByTime(0);
  expect(told).toEqual([1, 0]);
});

test("nothing waits to be told once the page is left: what waits would hold the connection and its session", () => {
  const { page, told, closed } = listened();
  page.dispatchEvent(event("click"));
  page.dispatchEvent(event("keyup", "a"));
  expect(jest.getTimerCount()).toBe(1);
  closed.abort();
  expect(jest.getTimerCount()).toBe(0);
  jest.advanceTimersByTime(1000);
  expect(told).toEqual([0, 0]);
});

test("an act is told also when the part that it was made on keeps it to itself", () => {
  // The terminal and the page's own commands stop what they take.
  const page = new EventTarget();
  page.addEventListener("wheel", (heard) => heard.stopImmediatePropagation());
  const { told } = listened(page);
  page.dispatchEvent(event("wheel"));
  jest.advanceTimersByTime(0);
  expect(told).toEqual([1, 0]);
});
