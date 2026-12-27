// WKEY-05 of the web monitor acceptance documents, in the page's logic: the
// key presses that the page makes for the key row. The key codes are those of
// UI Events, "Fixed virtual key codes" and "Optionally fixed", for a US
// keyboard. What a terminal is sent for each is the Page layer's.
import { expect, test } from "bun:test";
import { type Chord, joined, prefixed, pressed, written } from "../src/chords";
import { named } from "../src/keys";

/** A press as a browser tells of it: `held` is any of C, A and S. */
const press = (key: string, keyCode: number, held = ""): Chord => ({
  key,
  keyCode,
  ctrlKey: held.includes("C"),
  altKey: held.includes("A"),
  shiftKey: held.includes("S"),
});

test("each key of the row is the press of that key", () => {
  const keys: [string, Chord][] = [
    ["Esc", press("Escape", 27)],
    ["Tab", press("Tab", 9)],
    ["Left", press("ArrowLeft", 37)],
    ["Up", press("ArrowUp", 38)],
    ["Right", press("ArrowRight", 39)],
    ["Down", press("ArrowDown", 40)],
    ["PageUp", press("PageUp", 33)],
    ["PageDown", press("PageDown", 34)],
    ["End", press("End", 35)],
    ["Home", press("Home", 36)],
    ["Enter", press("Enter", 13)],
    ["Delete", press("Delete", 46)],
    ...Array.from({ length: 12 }, (_, at): [string, Chord] => [`F${at + 1}`, press(`F${at + 1}`, 112 + at)]),
    ["|", press("|", 220, "S")],
    ["/", press("/", 191)],
    ["-", press("-", 189)],
    ["~", press("~", 192, "S")],
    [":", press(":", 186, "S")],
  ];
  for (const [name, chord] of keys) {
    expect([name, pressed(name, [])]).toEqual([name, chord]);
  }
});

test("a key is pressed with every modifier that is held", () => {
  expect(pressed("Left", ["Ctrl"])).toEqual(press("ArrowLeft", 37, "C"));
  expect(pressed("Left", ["Alt"])).toEqual(press("ArrowLeft", 37, "A"));
  expect(pressed("Tab", ["Shift"])).toEqual(press("Tab", 9, "S"));
  expect(pressed("F1", ["Ctrl", "Alt", "Shift"])).toEqual(press("F1", 112, "CAS"));
  expect(pressed("/", ["Alt"])).toEqual(press("/", 191, "A"));
  expect(pressed("|", ["Alt"])).toEqual(press("|", 220, "AS"));
});

test("a typed character is the press of its key with Ctrl or Alt", () => {
  const characters: [string, Chord][] = [
    ["a", press("a", 65, "C")],
    ["c", press("c", 67, "C")],
    // A keyboard may begin with a capital by itself.
    ["C", press("c", 67, "C")],
    ["z", press("z", 90, "C")],
    [" ", press(" ", 32, "C")],
    ["[", press("[", 219, "C")],
    ["{", press("{", 219, "C")],
    ["\\", press("\\", 220, "C")],
    ["]", press("]", 221, "C")],
    ["^", press("^", 54, "C")],
    // Their bytes are those of Ctrl+Space and Ctrl+7.
    ["@", press("@", 32, "C")],
    ["_", press("_", 55, "C")],
    ["é", press("é", 0, "C")],
  ];
  for (const [text, chord] of characters) {
    expect([text, written(text, ["Ctrl"])]).toEqual([text, chord]);
  }
  expect(written("x", ["Alt"])).toEqual(press("x", 88, "A"));
  expect(written("X", ["Alt"])).toEqual(press("X", 88, "AS"));
  expect(written("x", ["Alt", "Shift"])).toEqual(press("X", 88, "AS"));
  expect(written("x", ["Ctrl", "Shift"])).toEqual(press("x", 88, "CS"));
  expect(written("é", ["Alt"])).toEqual(press("é", 0, "A"));
});

test("each character of a US keyboard has the code of its key, and Shift where its key needs it", () => {
  const plain = "`1234567890-=[]\\;',./";
  const shifted = "~!@#$%^&*()_+{}|:\"<>?";
  const codes = [192, 49, 50, 51, 52, 53, 54, 55, 56, 57, 48, 189, 187, 219, 221, 220, 186, 222, 188, 190, 191];
  for (const [at, code] of codes.entries()) {
    expect(written(plain[at], ["Alt"])).toEqual(press(plain[at], code, "A"));
    expect(written(shifted[at], ["Alt"])).toEqual(press(shifted[at], code, "AS"));
  }
});

test("a text that is a key by itself is that key", () => {
  expect(written("\x7f", ["Ctrl"])).toEqual(press("Backspace", 8, "C"));
  expect(written("\r", ["Alt"])).toEqual(press("Enter", 13, "A"));
  expect(written("\n", ["Shift"])).toEqual(press("Enter", 13, "S"));
});

test("Shift alone makes a typed character a capital, and a word is typed as it is", () => {
  expect(written("c", ["Shift"])).toBe("C");
  expect(written("é", ["Shift"])).toBe("É");
  expect(written("-", ["Shift"])).toBe("-");
  for (const held of [["Shift"], ["Ctrl"], ["Ctrl", "Alt"]] as const) {
    expect(written("word", held)).toBe("word");
    expect(written("", held)).toBe("");
  }
  // One character of two code units is one.
  expect(written("😀", ["Alt"])).toEqual(press("😀", 0, "A"));
});

test("a key of a keyboard keeps its Shift", () => {
  const left = { key: "ArrowLeft", keyCode: 37 };
  expect(joined({ ...left, shiftKey: false }, ["Ctrl"])).toEqual(press("ArrowLeft", 37, "C"));
  expect(joined({ ...left, shiftKey: true }, ["Alt"])).toEqual(press("ArrowLeft", 37, "AS"));
  expect(joined({ ...left, shiftKey: false }, ["Shift"])).toEqual(press("ArrowLeft", 37, "S"));
});

test("the prefix is a press that the library calls by its name", () => {
  const prefixes: [string, Chord][] = [
    ["Ctrl+5", press("5", 53, "C")],
    ["Ctrl+6", press("6", 54, "C")],
    ["Ctrl+7", press("7", 55, "C")],
    ["Ctrl+[", press("[", 219, "C")],
    ["Ctrl+\\", press("\\", 220, "C")],
    ["Ctrl+Space", press(" ", 32, "C")],
    ["Ctrl+B", press("b", 66, "C")],
  ];
  for (const [name, chord] of prefixes) {
    expect(prefixed(name)).toEqual(chord);
    expect(named({ ...chord, metaKey: false, isComposing: false }, false)).toBe(name);
  }
});
