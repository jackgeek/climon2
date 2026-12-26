// WTERM-08 of the web monitor acceptance documents, in the page's logic: the
// rectangle that the user marks. Each expectation is written from resolution
// #1139 (item LK37), whose prototype has the words, and #1137 (AC15).
import { expect, test } from "bun:test";
import { Marks } from "../src/marks";

const cell = (row: number, column: number) => ({ row, column });
const box = (top: number, bottom: number, left: number, right: number) => ({ top, bottom, left, right });
const ROOM = { rows: 50, columns: 20, page: 10 };

test("WTERM-08: a mouse marks from corner to corner, whichever way it goes", () => {
  const marks = new Marks();
  expect([marks.box, marks.at, marks.says(false)]).toEqual([undefined, undefined, "Drag from corner to corner"]);
  marks.starts(cell(5, 6));
  expect([marks.box, marks.says(false)]).toEqual([box(5, 5, 6, 6), "1 row × 1 column"]);
  marks.reaches(cell(3, 9));
  expect([marks.box, marks.says(false)]).toEqual([box(3, 5, 6, 9), "3 rows × 4 columns"]);
  marks.reaches(cell(6, 2));
  expect([marks.box, marks.at]).toEqual([box(5, 6, 2, 6), cell(6, 2)]);
  marks.starts(cell(1, 1));
  expect(marks.box).toEqual(box(1, 1, 1, 1));
  marks.clears();
  expect(marks.box).toBeUndefined();
});

test("WTERM-08: a finger taps two opposite corners, and a third tap begins anew", () => {
  const marks = new Marks();
  expect(marks.says(true)).toBe("Tap two opposite corners");
  marks.taps(cell(5, 6));
  expect(marks.says(true)).toBe("Tap the opposite corner");
  marks.taps(cell(2, 1));
  expect([marks.box, marks.says(true)]).toEqual([box(2, 5, 1, 6), "4 rows × 6 columns"]);
  marks.taps(cell(8, 8));
  expect([marks.box, marks.says(true)]).toEqual([box(8, 8, 8, 8), "Tap the opposite corner"]);
  // What else is marked, or nothing, ends what the first tap began.
  for (const ends of [
    () => marks.starts(cell(0, 0)),
    () => marks.moves("ArrowUp", true, ROOM),
    () => marks.clears(),
  ]) {
    marks.clears();
    marks.taps(cell(1, 1));
    ends();
    marks.taps(cell(3, 3));
    expect([marks.box, marks.says(true)]).toEqual([box(3, 3, 3, 3), "Tap the opposite corner"]);
  }
});

test("WTERM-08: the arrow keys move a cell from the last row on, and with Shift they mark", () => {
  const marks = new Marks();
  const at = (key: string, shift = false) => {
    expect(marks.moves(key, shift, ROOM)).toBe(true);
    return marks.at;
  };
  expect(at("ArrowUp")).toEqual(cell(49, 0));
  expect(at("ArrowUp")).toEqual(cell(48, 0));
  expect(at("ArrowRight")).toEqual(cell(48, 1));
  expect(at("ArrowRight")).toEqual(cell(48, 2));
  expect(at("ArrowLeft")).toEqual(cell(48, 1));
  expect(at("ArrowDown")).toEqual(cell(49, 1));
  expect(at("ArrowDown")).toEqual(cell(49, 1));
  expect(at("PageUp")).toEqual(cell(39, 1));
  expect(at("PageUp")).toEqual(cell(29, 1));
  expect(at("PageDown")).toEqual(cell(39, 1));
  expect(at("End")).toEqual(cell(39, 19));
  expect(at("Home")).toEqual(cell(39, 0));
  expect(at("ArrowLeft")).toEqual(cell(39, 0));
  expect(marks.box).toEqual(box(39, 39, 0, 0));
  at("ArrowDown", true);
  at("ArrowRight", true);
  expect(marks.box).toEqual(box(39, 40, 0, 1));
  at("ArrowUp");
  expect(marks.box).toEqual(box(39, 39, 1, 1));
  for (let press = 0; press < 5; press += 1) {
    at("PageUp");
  }
  expect(marks.at).toEqual(cell(0, 1));
  for (const key of ["a", "Tab", "Enter"]) {
    expect(marks.moves(key, false, ROOM)).toBe(false);
  }
  expect(marks.at).toEqual(cell(0, 1));
  // Shift marks from the first press on.
  marks.clears();
  at("ArrowUp", true);
  expect(marks.box).toEqual(box(49, 49, 0, 0));
});
