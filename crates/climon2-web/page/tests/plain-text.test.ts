// WTERM-08 of the web monitor acceptance documents, in the page's logic: the
// text that is copied. Each expectation is written from that row, from
// resolution #1137 (MB, AC4) and #1139 (item LK37), and from climon 1, whose
// decorations are the ones stripped (U+2500 to U+25FF).
import { expect, test } from "bun:test";
import { boxed, cells, lines, texts } from "../src/plain-text";

const row = (text: string, wrapped = false) => ({ text, wrapped });

test("WTERM-08: a line that wraps over rows is one line, with the blanks between them", () => {
  const rows = [row("one ", true), row("two", true), row("three"), row(""), row(" four")];
  for (const strip of [true, false]) {
    expect(lines(rows, strip)).toBe("one twothree\n\n four");
  }
  expect(lines([], true)).toBe("");
  // The last row of a snapshot can wrap too.
  expect(lines([row("one"), row("two", true)], false)).toBe("one\ntwo");
});

test("WTERM-08: decorations are blanks when they are stripped, and none is left at the end of a line", () => {
  const rows = [row("\u2500\u256e"), row("\u2502 a \u25ff b \u2502"), row("\u24ff\u2600 ", true), row("\u2500")];
  expect(lines(rows, false)).toBe("\u2500\u256e\n\u2502 a \u25ff b \u2502\n\u24ff\u2600 \u2500");
  expect(lines(rows, true)).toBe("\n  a   b\n\u24ff\u2600");
});

test("WTERM-08: a character has its marks in its first cell, and a wide one a second cell", () => {
  expect(cells("a\u65e5e\u0301b")).toEqual(["a", "\u65e5", "", "e\u0301", "b"]);
  expect(cells("\u65e5\u0301\u{1f600}c")).toEqual(["\u65e5\u0301", "", "\u{1f600}", "", "c"]);
  // A mark with nothing before it has a cell of its own.
  expect(cells("\u0301a")).toEqual(["\u0301", "a"]);
  expect(cells("")).toEqual([]);
});

test("WTERM-08: a rectangle is its cells of each row, without the blanks at the end", () => {
  const rows = [row("abcdef", true), row("a b   g"), row("a"), row("\u2502\u65e5x\u2502"), row("last")];
  const box = { top: 0, bottom: 3, left: 1, right: 4 };
  expect(boxed(texts(rows, false), box)).toBe("bcde\n b\n\n\u65e5x\u2502");
  expect(boxed(texts(rows, true), box)).toBe("bcde\n b\n\n\u65e5x");
  // A decoration leaves its column blank.
  expect(texts(rows, true)[3]).toBe(" \u65e5x ");
  expect(boxed(texts(rows, false), { ...box, top: 4, bottom: 4, left: 0, right: 0 })).toBe("l");
  // Half a wide character: its first half is the character, its second a blank.
  expect(boxed(texts(rows, false), { top: 3, bottom: 3, left: 0, right: 1 })).toBe("\u2502\u65e5");
  expect(boxed(texts(rows, false), { top: 3, bottom: 3, left: 2, right: 3 })).toBe(" x");
});
