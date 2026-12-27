// WTERM-10 of the web monitor acceptance documents, in the page's logic: when
// Snapshot mode is on, and what ends it. Each expectation is written from
// #1986 and from "Snapshot mode" of text-selection.md.
import { expect, test } from "bun:test";
import { Frozen, covers, gives, keeps, leaves } from "../src/frozen";

test("the mode is on from when it begins until it ends, for what the page showed", () => {
  const mode = new Frozen();
  expect([mode.on, mode.ends()]).toEqual([false, false]);
  mode.begins(["b/a", "live"]);
  expect([mode.on, mode.holds(["b/a", "live"])]).toEqual([true, true]);
  for (const about of [["b/b", "live"], ["b/a", "history"], ["b/a", "placeholder"], [undefined, undefined]]) {
    expect(mode.holds(about)).toBe(false);
  }
  expect([mode.ends(), mode.on, mode.ends()]).toEqual([true, false, false]);
  // With no session selected too.
  mode.begins([null, "none"]);
  expect([mode.on, mode.holds([null, "none"])]).toEqual([true, true]);
});

test("the palette, Copy selection and the toggle leave the mode on, and no other command and panel does", () => {
  expect(["palette", "selection.copy", "session.snapshot"].map(keeps)).toEqual([true, true, true]);
  expect(["clipboard.copy", "sessions.next", "web.copy", ""].map(keeps)).toEqual([false, false, false, false]);
  expect(["commands", "sessions"].map(covers)).toEqual([true, true]);
  expect(["copy", "compose", "keys", "this-browser", "links"].map(covers)).toEqual([false, false, false, false, false]);
});

const press = (key: string, rest: Partial<Record<"ctrlKey" | "altKey" | "metaKey", boolean>> = {}) => ({ key, ctrlKey: false, altKey: false, metaKey: false, ...rest });

test("a key for the session ends the mode, and one that is a command's, a prefix or the browser's does not", () => {
  const on = { used: false };
  for (const key of ["a", "Enter", "Escape", "ArrowUp", "F5", "Dead", "Process"]) {
    expect(leaves(press(key), on)).toBe(true);
  }
  // A prefix that is sent on its own, and one before a key that no command has.
  expect(leaves(press("5", { ctrlKey: true }), { used: true, types: "\x1d" })).toBe(true);
  expect(leaves(press("x"), { used: false, types: "\x1d" })).toBe(true);
  // It waits for its key, or the key is held down.
  expect(leaves(press("5", { ctrlKey: true }), { used: true })).toBe(false);
  // A command that ran has ended the mode already, and one that cannot run leaves it on.
  expect(leaves(press("p", { ctrlKey: true }), { used: true, run: "palette" })).toBe(false);
  expect(leaves(press("p"), { used: false, run: "palette" })).toBe(false);
  for (const key of ["Shift", "Control", "Alt", "Meta"]) {
    expect(leaves(press(key), on)).toBe(false);
  }
  expect(leaves(press("c", { metaKey: true }), on)).toBe(false);
});

test("a character that the terminal leaves to the browser is typed, and no key that is none", () => {
  expect(["a", "Z", "é", "😀"].map((key) => gives(press(key)))).toEqual(["a", "Z", "é", "😀"]);
  expect(gives(press("å", { altKey: true }))).toBe("å");
  expect(gives(press("@", { ctrlKey: true, altKey: true }))).toBe("@");
  expect(gives(press("v", { ctrlKey: true }))).toBe("");
  expect(["Enter", "F5", "Dead", ""].map((key) => gives(press(key)))).toEqual(["", "", "", ""]);
});
