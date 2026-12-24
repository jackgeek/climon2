// What the page tells the user of what they just did: for how long. The
// timer is Bun's fake one, which the test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { SHOWN, Said } from "../src/said";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

test("a line is shown for 3 seconds from the last thing told", () => {
  expect(SHOWN).toBe(3000);
  const line = { textContent: "" };
  const said = new Said(line);
  said.say("one");
  expect(line.textContent).toBe("one");
  jest.advanceTimersByTime(2999);
  said.say("two");
  expect(line.textContent).toBe("two");
  jest.advanceTimersByTime(2999);
  expect(line.textContent).toBe("two");
  jest.advanceTimersByTime(1);
  expect(line.textContent).toBe("");
});

test("nothing is told any more once it is cleared", () => {
  const line = { textContent: "" };
  const said = new Said(line);
  said.say("one");
  said.clear();
  expect(line.textContent).toBe("");
  // Whatever stands there then is another's.
  line.textContent = "another's";
  jest.advanceTimersByTime(3000);
  expect(line.textContent).toBe("another's");
});
