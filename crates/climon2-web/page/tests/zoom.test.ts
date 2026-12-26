// WUI-01 and WACC-09: which device is a phone, and who may zoom the page by fingers.
import { expect, test } from "bun:test";
import { widely, zooms } from "../src/zoom";

test("a wide window has the wide layout, but not that of a phone on its side", () => {
  expect(widely({ touch: false, wide: true, large: true })).toBe(true);
  expect(widely({ touch: false, wide: true, large: false })).toBe(true);
  expect(widely({ touch: true, wide: true, large: true })).toBe(true);
  expect(widely({ touch: true, wide: true, large: false })).toBe(false);
});

test("a narrow window has the phone layout on every device", () => {
  for (const touch of [true, false]) {
    for (const large of [true, false]) {
      expect(widely({ touch, wide: false, large })).toBe(false);
    }
  }
});

test("a phone zooms only where the preference is on, and every other device always", () => {
  expect(zooms(true, false, false)).toBe(false);
  expect(zooms(true, false, true)).toBe(true);
  expect(zooms(true, true, false)).toBe(true);
  expect(zooms(false, false, false)).toBe(true);
});
