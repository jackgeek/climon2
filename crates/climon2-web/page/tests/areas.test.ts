// WACC-03 of the web monitor acceptance documents, in the page's logic: the
// order in which the keyboard goes round the areas. Each expectation is
// written from resolution #1139, item 39, and the documents' row.
import { expect, test } from "bun:test";
import { type Area, around, crossed } from "../src/areas";

/** The areas that the keyboard comes to from the session, `by` one at a time, until it is back there. */
function round(show: readonly Area[], by: 1 | -1): Area[] {
  const been: Area[] = [];
  for (let at = crossed(show, undefined, by); at; at = crossed(show, at, by)) {
    been.push(at);
    expect(been.length).toBeLessThan(9);
  }
  return been;
}

test("WACC-03: the wide layout's areas go round in the agreed order, and both ways begin at the sidebar", () => {
  const wide = around(true);
  expect(round(wide, 1)).toEqual(["sidebar", "header", "annotations"]);
  expect(round(wide, -1)).toEqual(["sidebar"]);
  expect(crossed(wide, "annotations", -1)).toBe("header");
  expect(crossed(wide, "header", -1)).toBe("sidebar");
});

test("WACC-03: an area that does not show is passed by", () => {
  expect(round(["sidebar", "header"], 1)).toEqual(["sidebar", "header"]);
  expect(crossed([], undefined, 1)).toBeUndefined();
});

test("WACC-03: the phone layout goes round the strip and the key row", () => {
  const phone = around(false);
  expect(round(phone, 1)).toEqual(["strip", "keyRow"]);
  expect(crossed(phone, "keyRow", -1)).toBe("strip");
});
