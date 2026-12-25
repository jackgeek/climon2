// WKEY-05 of the web monitor acceptance documents, in the page's logic: the
// states of the key row's modifiers, and what a key is with them. Each
// expectation is written from that row and from resolution #241, "Typing and
// the key row".
import { expect, test } from "bun:test";
import { type Held, MODIFIERS, Modifiers } from "../src/modifiers";

const NONE = { isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, repeat: false };
const press = (key: string, keyCode: number, about: object = {}) => ({ key, keyCode, ...NONE, ...about });
const chord = (key: string, keyCode: number, about: object = {}) => ({
  key,
  keyCode,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...about,
});

/** Modifiers on which the user tapped `taps`, one after the other. */
function tapped(...taps: ("Ctrl" | "Alt" | "Shift")[]): Modifiers {
  const modifiers = new Modifiers();
  taps.forEach((tap) => modifiers.tap(tap));
  return modifiers;
}

test("one tap arms a modifier, two lock it and three release it, each by itself", () => {
  for (const modifier of MODIFIERS) {
    const modifiers = new Modifiers();
    const states = [0, 1, 2, 3].map(() => {
      modifiers.tap(modifier);
      return MODIFIERS.map((one) => modifiers.state(one));
    });
    const only = (state?: Held) => MODIFIERS.map((one) => (one === modifier ? state : undefined));
    expect(states).toEqual([only("armed"), only("locked"), only(), only("armed")]);
  }
});

test("an armed modifier is for one key, and a locked one for each", () => {
  const modifiers = tapped("Alt", "Ctrl", "Ctrl");
  expect(modifiers.down).toEqual(["Ctrl", "Alt"]);
  expect(modifiers.takes()).toEqual(["Ctrl", "Alt"]);
  expect(modifiers.takes()).toEqual(["Ctrl"]);
  expect(modifiers.takes()).toEqual(["Ctrl"]);
  modifiers.tap("Ctrl");
  expect(modifiers.takes()).toEqual([]);
  modifiers.tap("Alt");
  expect(modifiers.state("Alt")).toBe("armed");
});

test("what is armed is dropped alone, and all is cleared", () => {
  const modifiers = tapped("Shift", "Ctrl", "Ctrl");
  modifiers.drops();
  expect(modifiers.down).toEqual(["Ctrl"]);
  modifiers.clears();
  expect(modifiers.down).toEqual([]);
});

test("a key of a keyboard goes on as it is while nothing is down", () => {
  const modifiers = new Modifiers();
  expect(modifiers.joins(press("c", 67))).toBeUndefined();
  expect(modifiers.joins(press("c", 67, { repeat: true }))).toBeUndefined();
});

test("a key of a keyboard joins what is down, once for what is armed", () => {
  const modifiers = tapped("Ctrl");
  expect(modifiers.joins(press("c", 67))).toEqual(chord("c", 67, { ctrlKey: true }));
  // It is held down, and does no more.
  expect(modifiers.joins(press("c", 67, { repeat: true }))).toBe("");
  expect(modifiers.joins(press("c", 67, { repeat: true }))).toBe("");
  expect(modifiers.joins(press("c", 67))).toBeUndefined();
  expect(modifiers.joins(press("c", 67, { repeat: true }))).toBeUndefined();
});

test("a key that is held down repeats with a locked modifier", () => {
  const modifiers = tapped("Ctrl", "Ctrl");
  const word = chord("Backspace", 8, { ctrlKey: true });
  expect(modifiers.joins(press("Backspace", 8))).toEqual(word);
  expect(modifiers.joins(press("Backspace", 8, { repeat: true }))).toEqual(word);
  expect(modifiers.down).toEqual(["Ctrl"]);
});

test("a key that gives no character keeps its own Shift, and Shift makes a character a capital", () => {
  expect(tapped("Ctrl").joins(press("ArrowLeft", 37, { shiftKey: true }))).toEqual(
    chord("ArrowLeft", 37, { ctrlKey: true, shiftKey: true }),
  );
  expect(tapped("Shift").joins(press("c", 67))).toBe("C");
});

test("a key with a Ctrl or an Alt of its own, and one that is none by itself, leaves what is armed", () => {
  const modifiers = tapped("Shift");
  for (const about of [{ ctrlKey: true }, { altKey: true }, { metaKey: true }, { keyCode: 229 }, { key: "Shift" }]) {
    expect(modifiers.joins(press("c", 67, about))).toBeUndefined();
  }
  expect(modifiers.state("Shift")).toBe("armed");
});
