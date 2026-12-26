// WANN-03 of the web monitor acceptance documents in the page's logic: the
// height of the annotations drawer (resolution #1138, item 10).
import { expect, test } from "bun:test";
import { DrawerHeight, LEAST, most } from "../src/drawer-height";
import { choices } from "./preferences";

function drawer(annotations_height = 240) {
  const { choices: made, asked } = choices({ annotations_height });
  return { mine: new DrawerHeight(made), asked };
}

test("WANN-03: the drawer has its height, within half the column and never under its least", () => {
  const { mine, asked } = drawer();
  expect([mine.in(1000), mine.in(480), mine.in(479), mine.in(361)]).toEqual([240, 240, 239, 180]);
  expect([mine.in(300), LEAST]).toEqual([180, 180]);
  expect(drawer(20).mine.in(1000)).toBe(180);
  // What a screen reader is told of how high it may be.
  expect([most(1000), most(479), most(300)]).toEqual([500, 239, 180]);
  // A column that is low for now changes no choice.
  expect(asked()).toEqual([]);
});

test("WANN-03: a drag chooses the height where it is let go, and no other", () => {
  const { mine, asked } = drawer();
  for (const [to, height] of [[300.4, 300], [900, 400], [10, 180]]) {
    mine.drag(to, 800);
    expect([mine.in(800), asked()]).toEqual([height, []]);
  }
  mine.drag(320, 800);
  mine.drop();
  expect([mine.in(800), asked()]).toEqual([320, [["annotations_height", 320]]]);
  // It is over: to let go again chooses nothing.
  mine.drop();
  expect([mine.in(800), asked()]).toEqual([320, []]);
});

test("a drag that is taken from the user chooses nothing", () => {
  const { mine, asked } = drawer();
  mine.drag(300, 800);
  mine.cancel();
  mine.drop();
  expect([mine.in(800), asked()]).toEqual([240, []]);
});

test("a key moves the edge from where it is seen", () => {
  const { mine, asked } = drawer(390);
  mine.grow(-16, 600);
  mine.grow(16, 600);
  mine.grow(16, 600);
  expect([mine.in(600), asked()]).toEqual([300, [["annotations_height", 284], ["annotations_height", 300]]]);
});
