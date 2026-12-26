// The choices of the colour picker (resolution #1139, item 35; WANN-07 of
// the web monitor acceptance documents). The rows are written out here, as
// the resolution has them.
import { expect, test } from "bun:test";
import { ARROWS, ROWS, named } from "../src/swatches";

const FIRST = [null, "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
const SECOND = ["bright-black", "bright-red", "bright-green", "bright-yellow", "bright-blue", "bright-magenta", "bright-cyan", "bright-white"];

test("WANN-07: none and the eight colours are in one row, and the bright ones in the other", () => {
  expect(ROWS).toEqual([FIRST, SECOND]);
});

test("WANN-07: each choice has a name in words", () => {
  expect([null, "black", "bright-blue"].map(named)).toEqual(["none", "black", "bright blue"]);
});

test("WANN-07: Left and Right go along a row, whose ends meet", () => {
  for (const row of [FIRST, SECOND]) {
    for (const [at, colour] of row.entries()) {
      const next = row[at + 1] === undefined ? row[0] : row[at + 1];
      expect(ARROWS.ArrowRight(colour)).toBe(next);
      expect(ARROWS.ArrowLeft(next)).toBe(colour);
    }
  }
});

test("WANN-07: Up and Down each go between a colour and its bright form, and nowhere from none", () => {
  for (const key of ["ArrowUp", "ArrowDown"]) {
    expect(ARROWS[key](null)).toBeNull();
    for (const [at, bright] of SECOND.entries()) {
      expect(ARROWS[key](FIRST[at + 1])).toBe(bright);
      expect(ARROWS[key](bright)).toBe(FIRST[at + 1]);
    }
  }
  expect(Object.keys(ARROWS)).toHaveLength(4);
});
