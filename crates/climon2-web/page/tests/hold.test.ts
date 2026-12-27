// #2256: a key of the key row that is held down: when it is pressed first,
// how it repeats and what ends it. The timer is Bun's fake one, which the
// test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Hold, PACE, WAIT, repeats } from "../src/hold";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

/** A hold, and what came of it: each press, a repeat or not, and each end. */
function held(): { hold: Hold; seen: string[]; begins: (name: string) => void } {
  const seen: string[] = [];
  const hold = new Hold(() => seen.push("over"));
  const begins = (name: string) => hold.begins(name, (repeat) => seen.push(`${name}${repeat ? " again" : ""}`));
  return { hold, seen, begins };
}

test("only the arrows, Delete, Page up and Page down repeat", () => {
  for (const name of ["Left", "Down", "Up", "Right", "PageUp", "PageDown", "Delete"]) {
    expect(repeats(name)).toBe(true);
  }
  for (const name of ["Ctrl", "Alt", "Shift", "prefix", "Esc", "Tab", "Enter", "Home", "End", "F1", "F12", "a", "|"]) {
    expect(repeats(name)).toBe(false);
  }
});

test("a held key is pressed after 400 ms and again every 50 ms, until it ends", () => {
  expect([WAIT, PACE]).toEqual([400, 50]);
  const { hold, seen, begins } = held();
  begins("Left");
  jest.advanceTimersByTime(399);
  expect(seen).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(seen).toEqual(["Left"]);
  jest.advanceTimersByTime(49);
  expect(seen).toEqual(["Left"]);
  jest.advanceTimersByTime(1);
  expect(seen).toEqual(["Left", "Left again"]);
  jest.advanceTimersByTime(100);
  expect(seen).toEqual(["Left", "Left again", "Left again", "Left again"]);
  hold.ends();
  hold.ends();
  jest.advanceTimersByTime(1000);
  expect(seen).toEqual(["Left", "Left again", "Left again", "Left again", "over"]);
});

test("one that ends before it was pressed presses nothing, and is no hold", () => {
  const { hold, seen, begins } = held();
  begins("Left");
  jest.advanceTimersByTime(399);
  hold.ends();
  jest.advanceTimersByTime(1000);
  expect(seen).toEqual([]);
  expect(hold.made("Left", 1)).toBe(false);
});

test("a press that ends the hold is its last", () => {
  const seen: string[] = [];
  const hold: Hold = new Hold(() => seen.push("over"));
  hold.begins("Down", () => {
    seen.push("Down");
    hold.ends();
  });
  jest.advanceTimersByTime(1000);
  expect(seen).toEqual(["Down", "over"]);
});

test("the next hold ends the one before it", () => {
  const { seen, begins } = held();
  begins("Left");
  jest.advanceTimersByTime(400);
  begins("Up");
  expect(seen).toEqual(["Left", "over"]);
  jest.advanceTimersByTime(450);
  expect(seen).toEqual(["Left", "over", "Up", "Up again"]);
});

test("the click that ends a hold is of its making, and no other is", () => {
  const { hold, begins } = held();
  expect(hold.made("Left", 1)).toBe(false);
  begins("Left");
  expect(hold.made("Left", 1)).toBe(false);
  jest.advanceTimersByTime(400);
  hold.ends();
  expect(hold.made("Left", 1)).toBe(true);
  expect(hold.made("Up", 1)).toBe(false);
  // The browser counts no click of a keyboard or a screen reader.
  expect(hold.made("Left", 0)).toBe(false);
  // The finger is down again, and lifts before it is a hold.
  begins("Left");
  hold.ends();
  expect(hold.made("Left", 1)).toBe(false);
});
