// What the monitor library calls a key that a browser tells of, and the
// bytes of a key that is sent on where no terminal has the keyboard. The
// names are the binding vocabulary of docs/tui/keyboard.md; the bytes are
// those of the terminal monitor's hosts (docs/tui/keyboard.md, "Default
// keys") and of xterm's documents on control sequences.
import { expect, test } from "bun:test";
import { breaks, character, counts, named, sent, spoken } from "../src/keys";
import type { Key } from "../src/typing";

type Held = Partial<Pick<Key, "ctrlKey" | "altKey" | "metaKey" | "shiftKey" | "keyCode" | "isComposing">>;

function press(key: string, held: Held = {}): Key {
  return { key, keyCode: 0, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, ...held };
}
const ctrl = (key: string, held: Held = {}) => press(key, { ctrlKey: true, ...held });
const alt = (key: string, held: Held = {}) => press(key, { altKey: true, ...held });

test("a letter is its key, in capitals, and a capital is Shift and that key", () => {
  const names = [press("x"), press("X", { shiftKey: true }), press("X"), press("1"), press("?", { shiftKey: true }), press("é"), press("+")];
  // The third is as with Caps Lock.
  expect(names.map((key) => named(key, false))).toEqual(["X", "Shift+X", "Shift+X", "1", "?", "é", "+"]);
});

test("a key with Ctrl is named by its letter, whatever Caps Lock and the layout make of it", () => {
  const names = [
    ctrl("s"),
    ctrl("S"),
    ctrl("S", { shiftKey: true }),
    // The S key of a Russian layout.
    ctrl("ы", { keyCode: 83 }),
    // A letter of the layout's own, on a key that has no Latin letter.
    ctrl("ö", { keyCode: 192 }),
    // Characters that are no letters, on keys that have one elsewhere.
    ctrl(";", { keyCode: 83 }),
    ctrl("~", { keyCode: 83 }),
  ];
  expect(names.map((key) => named(key, false))).toEqual(["Ctrl+S", "Ctrl+S", "Ctrl+Shift+S", "Ctrl+S", undefined, undefined, undefined]);
});

test("Ctrl+Break is Ctrl and the Pause key, under each name that a browser has for it", () => {
  for (const key of ["Cancel", "Pause", "Attn"]) {
    // Shift and Alt change nothing, as in the terminal monitor.
    const held = [ctrl(key), ctrl(key, { shiftKey: true }), ctrl(key, { altKey: true })];
    expect(held.map(breaks)).toEqual([true, true, true]);
    expect([press(key), press(key, { shiftKey: true }), ctrl(key, { metaKey: true }), ctrl(key, { isComposing: true })].map(breaks)).toEqual([false, false, false, false]);
  }
  expect([ctrl("c"), ctrl("F15"), ctrl("ScrollLock"), ctrl("Control")].map(breaks)).toEqual([false, false, false, false]);
});

test("keys that send one control byte have one name", () => {
  const same: [string, Key[]][] = [
    ["Ctrl+5", [ctrl("]"), ctrl("5"), ctrl("(", { keyCode: 53 }), ctrl("+", { keyCode: 221 })]],
    ["Ctrl+6", [ctrl("6"), ctrl("^", { shiftKey: true }), ctrl("-", { keyCode: 54 })]],
    ["Ctrl+7", [ctrl("7"), ctrl("_", { shiftKey: true }), ctrl("(", { keyCode: 55 })]],
    ["Ctrl+Space", [ctrl(" "), ctrl("@", { shiftKey: true })]],
    ["Ctrl+[", [ctrl("["), ctrl("3"), ctrl("#", { keyCode: 51 }), ctrl("´", { keyCode: 219 })]],
    ["Ctrl+\\", [ctrl("\\"), ctrl("4"), ctrl("'", { keyCode: 52 }), ctrl("*", { keyCode: 220 })]],
  ];
  for (const [name, keys] of same) {
    expect(keys.map((key) => named(key, false))).toEqual(keys.map(() => name));
  }
  // With Shift the place says nothing: xterm.js sends no byte for it.
  expect(named(ctrl("%", { shiftKey: true, keyCode: 53 }), false)).toBeUndefined();
  expect(named(ctrl("+", { keyCode: 187 }), false)).toBeUndefined();
});

test("a key that has a name takes Ctrl or Alt, and Tab takes Shift", () => {
  const names: [Key, string | undefined][] = [
    [press("ArrowDown"), "Down"],
    [alt("ArrowDown"), "Alt+Down"],
    [alt("ArrowUp"), "Alt+Up"],
    [ctrl("ArrowRight"), "Ctrl+Right"],
    [press("ArrowLeft"), "Left"],
    [press("PageUp"), "PageUp"],
    [press("PageDown"), "PageDown"],
    [press("Home"), "Home"],
    [press("End"), "End"],
    [press("Delete"), "Delete"],
    [press("ArrowDown", { shiftKey: true }), undefined],
    [ctrl("ArrowDown", { altKey: true }), undefined],
    [press("Tab"), "Tab"],
    [press("Tab", { shiftKey: true }), "Shift+Tab"],
    [ctrl("Tab"), undefined],
    [press("Enter"), undefined],
    [press("Escape"), undefined],
    [press("F5"), undefined],
    [press(" "), undefined],
  ];
  for (const [key, name] of names) {
    expect([key, named(key, false)]).toEqual([key, name]);
  }
});

test("a character that Alt helps to type is that character", () => {
  expect(named(alt("x"), false)).toBe("Alt+X");
  expect(named(alt("X", { shiftKey: true }), false)).toBe("Alt+Shift+X");
  expect(named(alt("1"), false)).toBeUndefined();
  // AltGr, as Windows tells it.
  expect(named(ctrl("]", { altKey: true }), false)).toBe("]");
  expect(named(ctrl("x", { altKey: true }), false)).toBeUndefined();
  // Option.
  expect(named(alt("≈"), true)).toBe("≈");
  expect(named(alt("ArrowDown"), true)).toBe("Alt+Down");
});

test("a text of more than one character is no key", () => {
  expect(["x", "é", "xy", "x ", "\r", " ", ""].map(character)).toEqual(["X", "é", ...Array(5).fill(undefined)]);
});

test("what only changes another key, or is the browser's or an input method's, is no key", () => {
  for (const none of [
    press("Shift", { shiftKey: true }),
    ctrl("Control"),
    press("AltGraph"),
    press("CapsLock"),
    press("Dead"),
    press("s", { metaKey: true }),
    press("a", { isComposing: true }),
    press("Unidentified", { keyCode: 229 }),
  ]) {
    expect([none.key, counts(none)]).toEqual([none.key, false]);
  }
  expect([press("a"), ctrl("s"), press("Enter")].map(counts)).toEqual([true, true, true]);
});

test("a key that is sent on has the bytes that a terminal gives it", () => {
  const all: [string, string | undefined, string][] = [
    ["]", "Ctrl+5", "\x1d"],
    ["6", "Ctrl+6", "\x1e"],
    ["7", "Ctrl+7", "\x1f"],
    ["\\", "Ctrl+\\", "\x1c"],
    ["[", "Ctrl+[", "\x1b"],
    [" ", "Ctrl+Space", "\x00"],
    ["s", "Ctrl+S", "\x13"],
    ["T", "Ctrl+Shift+T", ""],
    ["x", "Alt+X", "\x1bx"],
    ["X", "Alt+Shift+X", "\x1bX"],
    ["x", "X", "x"],
    ["X", "Shift+X", "X"],
    ["+", "+", "+"],
    ["ArrowDown", "Alt+Down", "\x1b[1;3B"],
    ["ArrowRight", "Ctrl+Right", "\x1b[1;5C"],
    ["PageUp", "Ctrl+PageUp", "\x1b[5;5~"],
    ["PageDown", "PageDown", "\x1b[6~"],
    ["Delete", "Delete", "\x1b[3~"],
    ["ArrowLeft", "Left", "\x1b[D"],
    ["Home", "Home", "\x1b[H"],
    ["End", "End", "\x1b[F"],
    ["ArrowUp", "Up", "\x1b[A"],
    ["Tab", "Tab", "\t"],
    ["Tab", "Shift+Tab", "\x1b[Z"],
    ["Enter", undefined, "\r"],
    ["Escape", undefined, "\x1b"],
    ["Backspace", undefined, "\x7f"],
    [" ", undefined, " "],
    // No terminal has a byte for it.
    ["!", "Ctrl+!", ""],
    ["F5", undefined, ""],
  ];
  for (const [key, name, given] of all) {
    expect([name, sent({ key }, name)]).toEqual([name, given]);
  }
});

test("a key that has no name of the library's is called by its modifiers and the browser's name", () => {
  const names = [
    // These have one.
    press("Tab", { shiftKey: true }),
    ctrl("s"),
    // And these none.
    press("F5"),
    press("Escape"),
    press("Home", { ctrlKey: true, shiftKey: true }),
    press("ArrowUp", { shiftKey: true }),
    ctrl("t", { altKey: true }),
    ctrl(";"),
    press(" "),
    press(" ", { altKey: true }),
    ctrl("Enter"),
  ];
  expect(names.map((key) => spoken(key, false))).toEqual([
    ...["Shift+Tab", "Ctrl+S", "F5", "Escape", "Ctrl+Shift+Home", "Shift+Up"],
    ...["Ctrl+Alt+T", "Ctrl+;", "Space", "Alt+Space", "Ctrl+Enter"],
  ]);
  expect([spoken(alt("å"), true), spoken(alt("t"), true)]).toEqual(["å", "Alt+T"]);
});
