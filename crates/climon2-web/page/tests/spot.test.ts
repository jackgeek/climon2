// Where the keyboard goes when a panel closes (the logic of WACC-04): to what
// had it before, if that can have it still.
import { expect, test } from "bun:test";
import { Spot } from "../src/spot";

/** An element that is `kind`, with `boxes` on the page, and how it was given the focus. */
function element(kind: "body" | "button" | "off" | "textarea" | "input", boxes = 1) {
  const names = { body: ["body"], button: ["button"], off: ["button", ":disabled"], textarea: ["textarea"], input: ["input"] };
  const focused: unknown[] = [];
  return {
    focused,
    matches: (selector: string) => selector.split(", ").some((one) => names[kind].includes(one)),
    getClientRects: () => ({ length: boxes }),
    focus: (how: unknown) => void focused.push(how),
  };
}

test("what had the keyboard has it again, without the page being scrolled to it", () => {
  for (const kind of ["button", "textarea", "input"] as const) {
    const at = element(kind);
    const spot = new Spot(at);
    expect(spot.there(false)).toBe(true);
    expect(at.focused).toEqual([]);
    spot.focus();
    expect(at.focused).toEqual([{ preventScroll: true }]);
  }
});

test("what is gone, hidden or disabled cannot have it, nor can the page itself", () => {
  for (const touch of [false, true]) {
    expect(new Spot(element("button", 0)).there(touch)).toBe(false);
    expect(new Spot(element("off")).there(touch)).toBe(false);
    expect(new Spot(element("body")).there(touch)).toBe(false);
  }
});

test("on a touch device a field does not get it: that would bring up the on-screen keyboard", () => {
  expect(new Spot(element("textarea")).there(true)).toBe(false);
  expect(new Spot(element("input")).there(true)).toBe(false);
  expect(new Spot(element("button")).there(true)).toBe(true);
});
