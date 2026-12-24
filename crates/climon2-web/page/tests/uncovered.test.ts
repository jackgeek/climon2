// What the on-screen keyboard leaves of the page, worked out from what a
// browser says of its visual viewport.
import { expect, test } from "bun:test";
import { uncovered } from "../src/uncovered";

const WHOLE = 800;

test("without a keyboard the view has the whole page", () => {
  expect(uncovered({ height: 800, scale: 1, offsetTop: 0 }, WHOLE)).toBeUndefined();
  // What rounding takes is no keyboard.
  expect(uncovered({ height: 792, scale: 1, offsetTop: 0 }, WHOLE)).toBeUndefined();
  // Zoomed in, less of the page is seen, and none of it is covered.
  expect(uncovered({ height: 400, scale: 2, offsetTop: 130 }, WHOLE)).toBeUndefined();
});

test("a keyboard leaves the view what is above it", () => {
  expect(uncovered({ height: 791, scale: 1, offsetTop: 0 }, WHOLE)).toEqual({ height: 791, top: 0 });
  expect(uncovered({ height: 460, scale: 1, offsetTop: 0 }, WHOLE)).toEqual({ height: 460, top: 0 });
  // A browser that moved the page up to show the field has it follow.
  expect(uncovered({ height: 460, scale: 1, offsetTop: 90 }, WHOLE)).toEqual({ height: 460, top: 90 });
});

test("zoomed in, the view keeps its size and does not follow what the user looks at", () => {
  expect(uncovered({ height: 230, scale: 2, offsetTop: 90 }, WHOLE)).toEqual({ height: 460, top: 0 });
});
