// WUI-04 of the web monitor acceptance documents in the page's logic: when a
// finger along the strip is a swipe, and which way it goes.
import { expect, test } from "bun:test";
import { LEAST, SLIP, Swipe, liftedOn } from "../src/swipe";

/** What the swipes of a strip came to. */
function strip() {
  const went: number[] = [];
  const swipe = new Swipe((by) => went.push(by));
  return {
    swipe,
    went: () => went.splice(0),
    /** One finger goes `across` and `down` from where it touched. */
    draws(across: number, down = 0) {
      swipe.touches(1, 200, 500, true);
      swipe.lifts(1, 200 + across, 500 + down);
      return went.splice(0);
    },
  };
}

test("a swipe to the left goes on, and one to the right goes back", () => {
  const { draws } = strip();
  expect(draws(-LEAST)).toEqual([1]);
  expect(draws(LEAST)).toEqual([-1]);
  expect(draws(-300, 40)).toEqual([1]);
});

test("a tap, a short drag and one that goes up or down are no swipe", () => {
  const { draws } = strip();
  expect(draws(0)).toEqual([]);
  expect(draws(1 - LEAST)).toEqual([]);
  expect(draws(LEAST - 1)).toEqual([]);
  expect(draws(0, 300)).toEqual([]);
  // Twice as far across as down, and no less.
  expect(draws(-100, 50)).toEqual([1]);
  expect(draws(-100, -50)).toEqual([1]);
  expect(draws(-100, 51)).toEqual([]);
  expect(draws(100, -51)).toEqual([]);
});

test("#2582: a finger that goes no further than a tap slips may still be tapping", () => {
  const { swipe } = strip();
  expect(swipe.slips(200, 500)).toBe(false);
  swipe.touches(1, 200, 500, true);
  expect(swipe.slips(200, 500)).toBe(true);
  expect(swipe.slips(200 + SLIP, 500)).toBe(true);
  expect(swipe.slips(200, 500 - SLIP)).toBe(true);
  expect(swipe.slips(200 - SLIP - 1, 500)).toBe(false);
  expect(swipe.slips(200, 500 + SLIP + 1)).toBe(false);
  // Neither way alone is too far, and both together are.
  expect(swipe.slips(200 + 12, 500 + 12)).toBe(false);
  swipe.lifts(1, 200, 500);
  expect(swipe.slips(200, 500)).toBe(false);
});

test("two fingers, another finger and a touch that was taken are no swipe", () => {
  const { swipe, went } = strip();
  swipe.touches(1, 200, 500, true);
  swipe.touches(2, 260, 500, false);
  swipe.lifts(1, 0, 500);
  swipe.lifts(2, 0, 500);
  expect(went()).toEqual([]);
  // Another finger, elsewhere on the page, is lifted first.
  swipe.touches(3, 200, 500, true);
  swipe.lifts(4, 0, 500);
  expect(went()).toEqual([]);
  swipe.lifts(3, 0, 500);
  expect(went()).toEqual([1]);
  // It counts once.
  swipe.lifts(3, 0, 500);
  expect(went()).toEqual([]);
  swipe.touches(5, 200, 500, true);
  swipe.cancels();
  swipe.lifts(5, 0, 500);
  expect(went()).toEqual([]);
});

test("WANN-08: a finger that was lifted made a swipe or not, so that a swipe along the label is no tap on it", () => {
  const { swipe } = strip();
  const lifts = (across: number, id = 1) => {
    swipe.touches(1, 200, 500, true);
    return swipe.lifts(id, 200 + across, 500);
  };
  expect([lifts(-LEAST), lifts(LEAST), lifts(0), lifts(-LEAST, 2)]).toEqual([true, true, false, false]);
});

test("#2582: a finger is lifted on what it is within or at the edge of, if it is the only one", () => {
  const box = { left: 100, right: 144, top: 500, bottom: 555 };
  const at = (clientX: number, clientY: number) => ({ clientX, clientY });
  const lifts = (x: number, y: number) => liftedOn(box, { touches: [], changedTouches: [at(x, y)] });
  for (const [x, y] of [
    [120, 520],
    [100, 520],
    [144, 520],
    [120, 500],
    [120, 555],
  ] as const) {
    expect(lifts(x, y)).toBe(true);
  }
  for (const [x, y] of [
    [99, 520],
    [145, 520],
    [120, 499],
    [120, 556],
  ] as const) {
    expect(lifts(x, y)).toBe(false);
  }
  const on = at(120, 520);
  expect(liftedOn(box, { touches: [], changedTouches: [] })).toBe(false);
  expect(liftedOn(box, { touches: [], changedTouches: [on, on] })).toBe(false);
  expect(liftedOn(box, { touches: [on], changedTouches: [on] })).toBe(false);
});
