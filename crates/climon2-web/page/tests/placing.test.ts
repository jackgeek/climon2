// Where a toast goes (WTOAST-02 of the web monitor acceptance documents;
// resolutions #1137 and #241). The places are written by hand.
import { expect, test } from "bun:test";
import { type Box, GAP, spot } from "../src/placing";

const box = (left: number, top: number, width: number, height: number): Box => ({ left, top, width, height });
const ROOM = box(280, 52, 1000, 600);
const TOAST = { width: 300, height: 40 };

test("wtoast_02: a toast goes to the top right of its room, a gap from its edges", () => {
  expect(GAP).toBe(8);
  expect(spot(ROOM, TOAST, [])).toEqual({ left: 972, top: 60 });
  // One that is as wide as a phone's page has the same gap at both sides.
  expect(spot(box(0, 0, 390, 844), { width: 374, height: 40 }, [])).toEqual({ left: 8, top: 8 });
});

test("wtoast_02: what it would cover at the top moves it down, and no further than it must", () => {
  const under = (...taken: Box[]) => spot(box(0, 0, 316, 200), TOAST, taken);
  expect(under(box(0, 0, 316, 54))).toEqual({ left: 8, top: 62 });
  // Two that lie over each other, whichever is named first.
  expect(under(box(0, 0, 316, 54), box(0, 60, 316, 20))).toEqual({ left: 8, top: 88 });
  expect(under(box(0, 60, 316, 20), box(0, 0, 316, 54))).toEqual({ left: 8, top: 88 });
  // One further down leaves the first place.
  expect(under(box(0, 100, 316, 20))).toEqual({ left: 8, top: 8 });
});

test("wtoast_02: beside what is in the way is nearer than below it", () => {
  expect(spot(ROOM, TOAST, [box(1100, 52, 180, 100)])).toEqual({ left: 792, top: 60 });
  // Not where that is outside the room.
  expect(spot(ROOM, TOAST, [box(500, 52, 780, 100)])).toEqual({ left: 972, top: 160 });
});

test("wtoast_02: of the places at one height it takes the one furthest to the right", () => {
  const taken = [box(400, 52, 20, 100), box(1100, 52, 180, 100)];
  expect(spot(box(0, 52, 1280, 600), TOAST, taken)).toEqual({ left: 792, top: 60 });
  expect(spot(box(0, 52, 1280, 600), TOAST, taken.toReversed())).toEqual({ left: 792, top: 60 });
});

test("wtoast_02: things that only touch do not cover each other", () => {
  const at = { left: 972, top: 60 };
  expect(spot(ROOM, TOAST, [box(872, 60, 100, 40), box(1272, 60, 8, 40), box(972, 52, 300, 8), box(972, 100, 300, 9)])).toEqual(at);
  for (const covers of [box(873, 60, 100, 40), box(1271, 60, 9, 40), box(972, 52, 300, 9), box(972, 99, 300, 9)]) {
    expect(spot(ROOM, TOAST, [covers])).not.toEqual(at);
  }
});

test("wtoast_02: what is outside the room does not draw a toast out of it", () => {
  const at = { left: 972, top: 60 };
  for (const outside of [box(1000, 0, 36, 51), box(1300, 0, 700, 700), box(1285, 0, 700, 700), box(0, 0, 270, 700), box(1000, 700, 36, 36)]) {
    expect(spot(ROOM, TOAST, [outside])).toEqual(at);
  }
  // Beside the room there would be a place.
  expect(spot(ROOM, TOAST, [ROOM, box(1600, 52, 10, 10)])).toBeUndefined();
});

test("wtoast_02: with no clear place there is none", () => {
  expect(spot(ROOM, TOAST, [ROOM])).toBeUndefined();
  // Nor where the room is too small for it, with its gaps, by a pixel.
  expect(spot(box(0, 0, 316, 56), TOAST, [])).toEqual({ left: 8, top: 8 });
  expect(spot(box(0, 0, 315, 56), TOAST, [])).toBeUndefined();
  expect(spot(box(0, 0, 316, 55), TOAST, [])).toBeUndefined();
});
