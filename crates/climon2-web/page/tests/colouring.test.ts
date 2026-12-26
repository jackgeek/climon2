// WANN-07 of the web monitor acceptance documents in the page's logic: when
// a colour is saved, and what the picker is on meanwhile. Each expectation is
// written from that row, from resolution #1138 (items 19 to 22) and, where
// they are silent, from what a TUI monitor does (ANN-03).
import { expect, test } from "bun:test";
import { Colouring } from "../src/colouring";

const ERROR = { code: "unavailable", text: "Not connected" };

/** The colour of a session that has red, and what was asked to be saved since that was last read. */
function red() {
  const asked: (string | null)[] = [];
  let last = 0;
  const mine = new Colouring((colour) => {
    asked.push(colour);
    last += 1;
    return last;
  });
  mine.starts("red");
  return {
    mine,
    asked: () => asked.splice(0),
    /** The save `id` is answered, the last one if none is named. */
    answers: (error: typeof ERROR | null = null, id = last) => mine.answered({ type: "result", id, error }),
  };
}

test("WANN-07: a colour is saved at once, and the one that the picker is on is not", () => {
  const { mine, asked, answers } = red();
  mine.chooses("red");
  expect([asked(), mine.saved]).toEqual([[], true]);
  mine.chooses("blue");
  expect([asked(), mine.now, mine.saved]).toEqual([["blue"], "blue", false]);
  mine.chooses("blue");
  expect(answers()).toBe(false);
  expect([asked(), mine.now, mine.saved, mine.error]).toEqual([[], "blue", true, null]);
});

test("WANN-07: while one is not answered no other is sent, and then only the latest", () => {
  const { mine, asked, answers } = red();
  for (const colour of ["green", "yellow", "blue", null]) {
    mine.chooses(colour);
  }
  expect([asked(), mine.now]).toEqual([["green"], null]);
  // The answer to a request of another part of the page is none to this.
  expect(answers(ERROR, 9)).toBe(false);
  expect([asked(), mine.now, mine.error]).toEqual([[], null, null]);
  answers();
  expect([asked(), mine.now, mine.saved]).toEqual([[null], null, false]);
  answers();
  expect([asked(), mine.now, mine.saved]).toEqual([[], null, true]);
});

test("WANN-07: the latest is not sent when it is stored by then", () => {
  const { mine, asked, answers } = red();
  mine.chooses("green");
  mine.chooses("yellow");
  mine.chooses("green");
  expect(mine.now).toBe("green");
  answers();
  expect([asked(), mine.now, mine.saved]).toEqual([["green"], "green", true]);
});

test("WANN-07: a save that fails puts it back on what is stored, drops the one that waits and says why until the next choice", () => {
  const { mine, asked, answers } = red();
  mine.chooses("green");
  mine.chooses("yellow");
  expect(answers(ERROR)).toBe(true);
  expect([asked(), mine.now, mine.saved, mine.error]).toEqual([["green"], "red", true, ERROR]);
  mine.chooses("red");
  expect(mine.error).toEqual(ERROR);
  mine.chooses("blue");
  expect([asked(), mine.error]).toEqual([["blue"], null]);
});

test("the session's row says what was saved before the answer or after it, and drops no choice", () => {
  const { mine, asked, answers } = red();
  mine.chooses("green");
  mine.chooses("yellow");
  mine.hears("red");
  mine.hears("green");
  expect(mine.now).toBe("yellow");
  answers();
  mine.chooses("blue");
  answers();
  expect([asked(), mine.now]).toEqual([["green", "yellow", "blue"], "blue"]);
  // The row of the save before.
  mine.hears("yellow");
  mine.hears("blue");
  answers();
  expect(mine.now).toBe("blue");
  // The row as it was, told again, is no news.
  mine.chooses("cyan");
  answers();
  mine.hears("blue");
  expect(mine.now).toBe("cyan");
});

test("a save that the row tells of and that is answered as failed is what is stored", () => {
  const { mine, answers } = red();
  mine.chooses("green");
  mine.hears("green");
  answers(ERROR);
  expect(mine.now).toBe("green");
});

test("WANN-07: a colour from elsewhere shows at once, in place of the choice that waits", () => {
  const { mine, asked, answers } = red();
  mine.hears("cyan");
  expect([mine.now, mine.saved]).toEqual(["cyan", true]);
  mine.chooses("green");
  mine.chooses("yellow");
  mine.hears("white");
  expect([mine.now, mine.saved]).toEqual(["white", false]);
  answers();
  expect([asked(), mine.now, mine.saved]).toEqual([["green"], "white", true]);
  // The one that was asked for was stored after it.
  mine.chooses("blue");
  mine.hears("black");
  mine.hears("blue");
  answers();
  expect(mine.now).toBe("blue");
});

test("a colour from elsewhere takes the reason of a failure away", () => {
  const { mine, answers } = red();
  mine.chooses("green");
  answers(ERROR);
  mine.hears("cyan");
  expect(mine.error).toBeNull();
});

test("WANN-07: Revert is for the colour from when the keyboard came, or that another client stored since", () => {
  const { mine, answers } = red();
  expect(mine.reverted).toBeUndefined();
  mine.chooses("green");
  expect(mine.reverted).toBe("red");
  mine.chooses("red");
  expect(mine.reverted).toBeUndefined();
  mine.chooses(null);
  // The latest that the picker showed, answered or not.
  mine.enters();
  expect(mine.reverted).toBeUndefined();
  mine.chooses("blue");
  expect(mine.reverted).toBeNull();
  answers();
  mine.hears("cyan");
  expect(mine.reverted).toBeUndefined();
  mine.chooses("blue");
  expect(mine.reverted).toBe("cyan");
});

test("a lost connection leaves what is stored, and another session its own colour", () => {
  const { mine, asked, answers } = red();
  mine.chooses("green");
  mine.chooses("yellow");
  mine.loses();
  expect([mine.now, mine.saved, mine.error]).toEqual(["red", true, { code: "unavailable", text: null }]);
  expect(answers()).toBe(false);
  expect([mine.now, asked()]).toEqual(["red", ["green"]]);
  mine.chooses("green");
  answers(ERROR);
  mine.chooses("blue");
  mine.starts("white");
  expect([mine.now, mine.saved, mine.reverted, mine.error]).toEqual(["white", true, undefined, null]);
  mine.chooses("blue");
  answers(ERROR);
  mine.starts(null);
  expect([mine.now, mine.error]).toEqual([null, null]);
  mine.hears(null);
  mine.hears("green");
  expect(mine.now).toBe("green");
});
