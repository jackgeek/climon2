import { expect, test } from "bun:test";
import { EMPTY, erased, typed, whole } from "../src/code";

/** The boxes that hold `text`, a `.` for each empty one. */
function boxes(text: string): string[] {
  return Array.from(text, (one) => (one === "." ? "" : one));
}

test("there are eight boxes, empty at first", () => {
  expect(EMPTY).toEqual(boxes("........"));
});

test("a typed character fills its box, in upper case, and the next box is next", () => {
  expect(typed(EMPTY, 0, "k")).toEqual({ boxes: boxes("K......."), focus: 1 });
  expect(typed(boxes("K......."), 1, "7")).toEqual({ boxes: boxes("K7......"), focus: 2 });
  expect(typed(boxes("K7Q2MZ4."), 7, "t")).toEqual({ boxes: boxes("K7Q2MZ4T"), focus: 7 });
  // A character typed over another takes its place.
  expect(typed(boxes("K7......"), 0, "a")).toEqual({ boxes: boxes("A7......"), focus: 1 });
});

test("a space, a hyphen and anything else a code cannot hold fill no box", () => {
  for (const text of [" ", "-", "\n", "é", "_", "/", ":", "@", "[", "`", "{"]) {
    expect(typed(boxes("K7Q2...."), 4, text)).toEqual({ boxes: boxes("K7Q2...."), focus: 4 });
  }
  // The first and the last of the digits and of the letters do.
  expect(typed(EMPTY, 0, "09azAZ")).toEqual({ boxes: boxes("09AZAZ.."), focus: 6 });
});

test("a pasted code fills the boxes from where it was pasted", () => {
  for (const pasted of ["7KQ2 MZ4T", "7kq2-mz4t", "7kq2mz4t", "  7KQ2 MZ4T\n"]) {
    expect(typed(EMPTY, 0, pasted)).toEqual({ boxes: boxes("7KQ2MZ4T"), focus: 7 });
  }
  expect(typed(boxes("AB......"), 2, "cd-ef")).toEqual({ boxes: boxes("ABCDEF.."), focus: 6 });
  // What does not fit is dropped.
  expect(typed(boxes("ABCDEF.."), 6, "ghij")).toEqual({ boxes: boxes("ABCDEFGH"), focus: 7 });
});

test("a box that was emptied is empty, and stays the one typed in", () => {
  expect(typed(boxes("K7Q....."), 1, "")).toEqual({ boxes: boxes("K.Q....."), focus: 1 });
});

test("erasing in an empty box empties the one before it and goes there", () => {
  expect(erased(boxes("K7......"), 2)).toEqual({ boxes: boxes("K......."), focus: 1 });
  expect(erased(boxes("K......."), 1)).toEqual({ boxes: boxes("........"), focus: 0 });
  expect(erased(boxes(".7......"), 0)).toEqual({ boxes: boxes(".7......"), focus: 0 });
});

test("the code is whole once every box is filled", () => {
  expect(whole(boxes("7KQ2MZ4T"))).toBe("7KQ2MZ4T");
  expect(whole(boxes("7KQ2MZ4."))).toBeNull();
  expect(whole(boxes(".KQ2MZ4T"))).toBeNull();
  expect(whole(EMPTY)).toBeNull();
});

test("the boxes given are never changed", () => {
  const given = boxes("K7......");
  typed(given, 2, "abc");
  erased(given, 2);
  expect(given).toEqual(boxes("K7......"));
});
