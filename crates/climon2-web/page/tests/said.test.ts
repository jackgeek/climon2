// What the page tells the user of what they just did: for how long. The
// timer is Bun's fake one, which the test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { SHOWN, Said } from "../src/said";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

test("a line is shown for 3 seconds from the last thing told", () => {
  expect(SHOWN).toBe(3000);
  const marked: Record<string, string> = {};
  const line = { textContent: "", setAttribute: (name: string, value: string) => void (marked[name] = value) };
  const said = new Said(line, () => {});
  said.say("one");
  expect(line.textContent).toBe("one");
  // WTERM-03: it may hold another party's text, and is one of the page's places for such.
  expect(marked).toEqual({ "data-plain": "said", dir: "auto" });
  jest.advanceTimersByTime(2999);
  said.say("two");
  expect(line.textContent).toBe("two");
  jest.advanceTimersByTime(2999);
  expect(line.textContent).toBe("two");
  jest.advanceTimersByTime(1);
  expect(line.textContent).toBe("");
});

test("nothing is told any more once it is cleared", () => {
  const line = { textContent: "", setAttribute() {} };
  const said = new Said(line, () => {});
  said.say("one");
  said.clear();
  expect(line.textContent).toBe("");
  // Whatever stands there then is another's.
  line.textContent = "another's";
  jest.advanceTimersByTime(3000);
  expect(line.textContent).toBe("another's");
});

test("#2211: a line that is true no longer is taken back, and no other", () => {
  const line = { textContent: "", setAttribute() {} };
  let changed = 0;
  const said = new Said(line, () => (changed += 1));
  said.say("one");
  said.unsay(["two", "three"]);
  expect([line.textContent, changed]).toEqual(["one", 1]);
  said.unsay(["two", "one"]);
  expect([line.textContent, changed]).toEqual(["", 2]);
  // Its time is over with it.
  jest.advanceTimersByTime(3000);
  expect(changed).toBe(2);
});

test("WSEL-07: it says when it comes over the session and when it goes", () => {
  const line = { textContent: "", setAttribute() {} };
  const told: boolean[] = [];
  const said: Said = new Said(line, () => told.push(said.shown));
  expect(said.shown).toBe(false);
  said.say("one");
  expect(told).toEqual([true]);
  jest.advanceTimersByTime(2999);
  expect(told).toEqual([true]);
  jest.advanceTimersByTime(1);
  expect(told).toEqual([true, false]);
  // Cleared with the page's web view, it has nobody to tell.
  said.say("two");
  said.clear();
  jest.advanceTimersByTime(3000);
  expect(said.shown).toBe(false);
  expect(told).toEqual([true, false, true]);
});
