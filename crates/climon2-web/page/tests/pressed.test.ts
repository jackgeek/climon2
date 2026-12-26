import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { CLICKS, Pressed } from "../src/pressed";

beforeEach(() => {
  jest.useFakeTimers();
});
afterEach(() => {
  jest.useRealTimers();
});

/** A list on a page, what the user does there, and what was moved. */
function pressing() {
  const heard: Record<string, () => void> = {};
  const hears = (where: string) => ({
    addEventListener(event: string, listener: () => void) {
      heard[`${where} ${event}`] = listener;
    },
  });
  const host = { ...hears("list"), ownerDocument: hears("page") };
  const pressed = new Pressed(host as unknown as HTMLElement);
  const moved: string[] = [];
  return {
    moved,
    moves: (what: string) => pressed.moves(() => moved.push(what)),
    downs: () => heard["list pointerdown"](),
    ups: () => heard["page pointerup"](),
    clicks: () => heard["page click"](),
    cancels: () => heard["page pointercancel"](),
  };
}

test("with nothing pressed the list moves at once, and once", () => {
  const { moved, moves, ups, clicks } = pressing();
  moves("a");
  moves("b");
  expect(moved).toEqual(["a", "b"]);
  // The user pressed something else on the page.
  ups();
  clicks();
  jest.advanceTimersByTime(CLICKS);
  expect(moved).toEqual(["a", "b"]);
});

test("while something is pressed nothing moves, and after its click the latest move is made", () => {
  const { moved, moves, downs, ups, clicks } = pressing();
  downs();
  moves("a");
  moves("b");
  jest.advanceTimersByTime(100 * CLICKS);
  expect(moved).toEqual([]);
  ups();
  expect(moved).toEqual([]);
  clicks();
  expect(moved).toEqual(["b"]);
  moves("c");
  jest.advanceTimersByTime(CLICKS);
  expect(moved).toEqual(["b", "c"]);
});

test("a press that ends with no click is over a while after the release", () => {
  const { moved, moves, downs, ups } = pressing();
  downs();
  moves("a");
  ups();
  jest.advanceTimersByTime(CLICKS - 1);
  expect(moved).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(moved).toEqual(["a"]);
  moves("b");
  expect(moved).toEqual(["a", "b"]);
});

test("a press that the browser takes for something else, such as a scroll, is over", () => {
  const { moved, moves, downs, cancels } = pressing();
  downs();
  moves("a");
  cancels();
  expect(moved).toEqual(["a"]);
});

test("the release before a click, or before the next press, ends no later press", () => {
  const { moved, moves, downs, ups, clicks } = pressing();
  downs();
  ups();
  clicks();
  downs();
  moves("a");
  jest.advanceTimersByTime(CLICKS);
  expect(moved).toEqual([]);
  ups();
  jest.advanceTimersByTime(CLICKS - 1);
  downs();
  jest.advanceTimersByTime(CLICKS);
  expect(moved).toEqual([]);
  // Two fingers let go one after the other: the last one counts.
  ups();
  jest.advanceTimersByTime(CLICKS - 1);
  ups();
  jest.advanceTimersByTime(CLICKS - 1);
  expect(moved).toEqual([]);
  clicks();
  expect(moved).toEqual(["a"]);
});
