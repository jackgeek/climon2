import { expect, test } from "bun:test";
import { Finger } from "../src/finger";

/** The height of a row. */
const ROW = 20;

function started() {
  const drawn: number[] = [];
  const finger = new Finger((rows) => drawn.push(rows));
  return { finger, moves: (y: number) => [finger.moves(y, ROW), ...drawn.splice(0)] };
}

test("the rows follow one finger, a whole row at a time", () => {
  const { finger, moves } = started();
  finger.touches(1, 100, true);
  expect(moves(119)).toEqual([false]);
  expect(moves(120)).toEqual([true, -1]);
  expect(moves(139)).toEqual([false]);
  expect(moves(185)).toEqual([true, -3]);
  // Back up, from where the last row was full: 180.
  expect(moves(161)).toEqual([false]);
  expect(moves(160)).toEqual([true, 1]);
  expect(moves(95)).toEqual([true, 3]);
});

test("a finger that is lifted and one that comes after it begin anew", () => {
  const { finger, moves } = started();
  finger.touches(1, 100, true);
  moves(115);
  finger.lifts(1);
  expect(moves(300)).toEqual([false]);
  finger.touches(2, 300, true);
  expect(moves(319)).toEqual([false]);
  expect(moves(320)).toEqual([true, -1]);
});

test("two fingers scroll nothing, and the one that stays goes on from where it is", () => {
  const { finger, moves } = started();
  finger.touches(1, 100, true);
  finger.touches(2, 200, false);
  expect(moves(300)).toEqual([false]);
  finger.lifts(2);
  expect(moves(300)).toEqual([false]);
  expect(moves(319)).toEqual([false]);
  expect(moves(320)).toEqual([true, -1]);
});

test("a first finger is the only one, whatever became of those before it", () => {
  const { finger, moves } = started();
  // The browser never said that these were lifted.
  finger.touches(1, 100, true);
  finger.touches(2, 100, false);
  finger.touches(3, 100, true);
  expect(moves(120)).toEqual([true, -1]);
});
