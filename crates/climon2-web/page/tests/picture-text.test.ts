// WTERM-10 of the web monitor acceptance documents, in the page's logic: the
// text that Copy selection copies of Snapshot mode's picture. Each
// expectation is written from #1986 and from "Copying" of text-selection.md.
import { expect, test } from "bun:test";
import { beside, inside, joined, outside, plain, shown, within } from "../src/picture-text";

const box = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });
const cells = (line: number, ...texts: string[]) => texts.map((text) => ({ text, line, cells: true }));
const words = (line: number, ...texts: string[]) => texts.map((text) => ({ text, line, cells: false }));

test("each row of the session is one line, and a blank row an empty one", () => {
  expect(joined([...cells(1, "red", " and ", "blue   "), ...cells(2, ""), ...cells(3, "  end")])).toBe("red and blue\n\n  end");
});

test("texts that stand beside each other are on one line with a space between, and others on lines of their own", () => {
  expect(joined([...words(1, "api", "Running"), ...words(2, "Controlling"), ...cells(3, "$ ls")])).toBe("api Running\nControlling\n$ ls");
});

test("a copy with no text in it is empty", () => {
  expect(joined([])).toBe("");
  expect(joined([...cells(1, "  "), ...cells(2, "")])).toBe("");
});

test("a copy has plain spaces, and nothing that draws nothing", () => {
  expect(plain("a\u00a0b\u00a0c")).toBe("a b c");
  expect(plain("a\u200bb\u202ec\u2066d\ufeffe\x07f\x1bg\u{e0041}")).toBe("abcdefg");
  expect(plain("one\ntwo")).toBe("one\ntwo");
  expect(joined(words(1, "x\u00a0\u200b"))).toBe("x");
});

test("a place is in a room, partly or not at all", () => {
  const room = box(10, 10, 110, 60);
  expect(within(box(0, 0, 50, 20), room)).toEqual(box(10, 10, 50, 20));
  expect(within(box(20, 20, 200, 90), room)).toEqual(box(20, 20, 110, 60));
  expect(outside(box(20, 20, 30, 30), room)).toBe(false);
  // It only touches the room, at each side.
  for (const touches of [box(0, 20, 10, 30), box(110, 20, 120, 30), box(20, 0, 30, 10), box(20, 60, 30, 70)]) {
    expect(outside(touches, room)).toBe(true);
  }
  expect(inside(room, room)).toBe(true);
  // Up to a pixel is no part that cannot be seen.
  expect(inside(box(9, 9, 111, 61), room)).toBe(true);
  for (const more of [box(8, 10, 110, 60), box(10, 8, 110, 60), box(10, 10, 112, 60), box(10, 10, 110, 62)]) {
    expect(inside(more, room)).toBe(false);
  }
});

const text = (written: string, left = 0, top = 0) =>
  [...written].map((character, at) => ({ text: character, box: box(left + at * 10, top, left + at * 10 + 10, top + 20) }));

test("of a text that is cut only what is seen is there, with dots where the page has them", () => {
  const room = box(0, 0, 50, 100);
  expect(shown(text("abcdefgh"), room, false)).toBe("abcde");
  expect(shown(text("abcdefgh"), room, true)).toBe("abcd…");
  expect(shown(text("abcde"), room, true)).toBe("abcde");
  // At the other side too, and up to a pixel at either.
  expect(shown(text("abcdefgh", -30), room, false)).toBe("defgh");
  expect(shown(text("abcdef", -1), room, false)).toBe("abcde");
  expect(shown(text("abcde", 1), room, false)).toBe("abcde");
  expect(shown(text("abcde", 2), room, false)).toBe("abcd");
  expect(shown(text("abcde", -2), room, false)).toBe("bcde");
  // A row that is scrolled halfway out is there, and one that is out is not.
  expect(shown(text("ab", 0, 90), room, false)).toBe("ab");
  expect(shown(text("ab", 0, 100), room, true)).toBe("");
});

test("what stands at the right of something is beside it, and what stands lower is not", () => {
  const before = box(10, 10, 50, 30);
  expect(beside(before, box(60, 12, 90, 28))).toBe(true);
  expect(beside(before, box(49, 0, 90, 50))).toBe(true);
  expect(beside(before, box(48, 10, 90, 30))).toBe(false);
  expect(beside(before, box(60, 30, 90, 50))).toBe(false);
  expect(beside(before, box(60, 20, 90, 40))).toBe(false);
  expect(beside(before, box(60, 0, 90, 20))).toBe(false);
  expect(beside(before, box(60, 0, 90, 22))).toBe(true);
});
