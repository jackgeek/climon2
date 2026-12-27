// The on-screen keyboard of an iPhone that has been turned (#2545). The
// numbers are those that a Home Screen app was told in the iOS 27.3 Simulator.
import { expect, test } from "bun:test";
import { Turned, onHomeScreen } from "../src/turned";

const UPRIGHT = { whole: 812, wide: 402, typing: true };
const SIDEWAYS = { whole: 402, wide: 750, typing: true };
const says = (height: number, scale = 1, offsetTop = 0) => ({ height, scale, offsetTop });
/** What the keyboard, and what its bar alone, leaves of an upright page. */
const KEYBOARD = says(443);
const BAR = says(744);
const NONE = says(812);

/** A phone whose keyboard came up and went, as `up` says, before it was turned. */
function turned(...up: ReturnType<typeof says>[]): Turned {
  const phone = new Turned();
  for (const one of up) {
    phone.leaves(one, UPRIGHT);
    phone.leaves(NONE, UPRIGHT);
  }
  phone.turns();
  return phone;
}

test("a keyboard that the browser counts is where it says", () => {
  const phone = new Turned();
  expect(phone.leaves(NONE, UPRIGHT)).toBeUndefined();
  expect(phone.leaves(KEYBOARD, UPRIGHT)).toEqual({ height: 443, top: 0 });
});

test("the bar alone stands for the keyboard, as high as it was last", () => {
  const phone = turned(says(460), KEYBOARD);
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
  expect(phone.leaves(says(744, 1, 9), UPRIGHT)).toEqual({ height: 443, top: 9 });
  expect(phone.leaves(NONE, UPRIGHT)).toBeUndefined();
  // Again and again, and after more turns.
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
  phone.turns();
  phone.turns();
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
});

test("a page that was loaded after the turn knows nothing of it, and goes by the bar all the same", () => {
  const phone = new Turned();
  for (const _ of [1, 2]) {
    expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 812 - 385, top: 0 });
    phone.leaves(NONE, UPRIGHT);
  }
});

test("a keyboard that was never counted is estimated, for each side of the phone", () => {
  expect(turned(KEYBOARD).leaves(says(334), SIDEWAYS)).toEqual({ height: 402 - 255, top: 0 });
  // Up to 100 pixels are a bar, and more are a keyboard.
  expect(turned().leaves(says(712), UPRIGHT)).toEqual({ height: 812 - 385, top: 0 });
  expect(turned().leaves(says(711), UPRIGHT)).toEqual({ height: 711, top: 0 });
  // One of 100 pixels is no keyboard to remember either.
  expect(turned(says(712)).leaves(BAR, UPRIGHT)).toEqual({ height: 812 - 385, top: 0 });
  // A page as high as it is wide has the smaller estimate.
  expect(turned().leaves(says(334), { ...SIDEWAYS, wide: 402 })).toEqual({ height: 402 - 255, top: 0 });
});

test("what is said while the phone turns is not remembered", () => {
  const phone = turned(KEYBOARD);
  // Its page is upright already, and what is seen is still the other side's.
  phone.leaves(says(402), UPRIGHT);
  phone.turns();
  phone.leaves(NONE, UPRIGHT);
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
});

test("a keyboard that is gone is not counted, and not remembered", () => {
  const phone = turned(KEYBOARD);
  expect(phone.leaves(says(340), { ...UPRIGHT, typing: false })).toBeUndefined();
  phone.leaves(NONE, UPRIGHT);
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
});

test("what was covered is remembered for the side of the phone it was covered on", () => {
  const phone = new Turned();
  phone.leaves(KEYBOARD, UPRIGHT);
  // The page is laid out for the other side before the turn is said.
  phone.leaves(says(402), SIDEWAYS);
  phone.turns();
  expect(phone.leaves(says(334), SIDEWAYS)).toEqual({ height: 402 - 255, top: 0 });
  phone.leaves(says(402), SIDEWAYS);
  expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
});

test("a key that no on-screen keyboard has says that the bar is alone, until a keyboard is counted", () => {
  for (const key of ["Alt", "ArrowUp", "Control", "End", "Escape", "Home", "Meta", "PageDown", "Tab"]) {
    const phone = turned(KEYBOARD);
    for (const typed of ["a", "Enter", "Backspace", "Shift", "Unidentified", "", "TheEnd"]) {
      expect(phone.pressed(typed)).toBe(false);
    }
    expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
    expect(phone.pressed(key)).toBe(true);
    expect(phone.pressed(key)).toBe(false);
    expect(phone.pressed("a")).toBe(false);
    expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 744, top: 0 });
    phone.leaves(KEYBOARD, UPRIGHT);
    phone.leaves(NONE, UPRIGHT);
    expect(phone.leaves(BAR, UPRIGHT)).toEqual({ height: 443, top: 0 });
  }
});

test("a page that is zoomed in is left as the browser says", () => {
  const phone = turned();
  expect(phone.leaves(says(372, 2, 30), UPRIGHT)).toEqual({ height: 744, top: 0 });
  expect(phone.leaves(says(200, 2), { ...UPRIGHT, typing: false })).toEqual({ height: 400, top: 0 });
});

test("only a web app of an iPhone's Home Screen is one", () => {
  expect(onHomeScreen(true, { width: 402, height: 874 })).toBe(true);
  expect(onHomeScreen(true, { width: 874, height: 402 })).toBe(true);
  expect(onHomeScreen(true, { width: 499, height: 900 })).toBe(true);
  expect(onHomeScreen(true, { width: 500, height: 900 })).toBe(false);
  expect(onHomeScreen(false, { width: 402, height: 874 })).toBe(false);
  expect(onHomeScreen(undefined, { width: 402, height: 874 })).toBe(false);
});
