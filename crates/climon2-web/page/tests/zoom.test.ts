// WACC-09: who may zoom the page by fingers.
import { expect, test } from "bun:test";
import { zooms } from "../src/zoom";

const WIDE = 700;
const PHONE = { width: 390, height: 760 };

test("a phone zooms only where the preference is on, upright and on its side", () => {
  for (const size of [PHONE, { width: 760, height: 390 }, { width: 699, height: 900 }, { width: 900, height: 699 }]) {
    expect(zooms(true, size, WIDE, false)).toBe(false);
    expect(zooms(true, size, WIDE, true)).toBe(true);
  }
});

test("a tablet and a device with a mouse always zoom", () => {
  expect(zooms(true, { width: 700, height: 900 }, WIDE, false)).toBe(true);
  expect(zooms(true, { width: 900, height: 700 }, WIDE, false)).toBe(true);
  expect(zooms(false, PHONE, WIDE, false)).toBe(true);
});
