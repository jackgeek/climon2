import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Terminal } from "@xterm/xterm";
import { Alternate } from "../src/alternate";

beforeEach(() => {
  jest.useFakeTimers();
});

afterEach(() => {
  jest.useRealTimers();
});

const UP = "\x1b[A";
const DOWN = "\x1b[B";

function started() {
  const terminal = new Terminal({ allowProposedApi: true, cols: 20, rows: 3 });
  const typed: string[] = [];
  terminal.onData((text) => typed.push(text));
  // What it tells xterm.js of the wheel, which only a document has.
  let wheel = () => false;
  terminal.attachCustomWheelEventHandler = (leaves) => {
    wheel = () => leaves({} as WheelEvent);
  };
  const alternate = new Alternate(terminal);
  return {
    alternate,
    /** What the finger types over the screen that `output` made, and whether xterm.js may have the wheel there. */
    after(output: string) {
      terminal.write(output);
      jest.runAllTimers();
      alternate.drawn(-2);
      alternate.drawn(1);
      return [typed.splice(0), wheel()];
    },
  };
}

const KEYS = [`${UP}${UP}`, DOWN];

test("over the alternate screen the wheel and a finger are cursor keys only where the program asked for that", () => {
  const { after } = started();
  expect(after("")).toEqual([[], true]);
  expect(after("\x1b[?1049h")).toEqual([[], false]);
  expect(after("\x1b[?1049l")).toEqual([[], true]);
  // The mode alone does nothing on the normal screen.
  expect(after("\x1b[?1007h")).toEqual([[], true]);
  expect(after("\x1b[?1049h")).toEqual([KEYS, true]);
  expect(after("\x1b[?1007l")).toEqual([[], false]);
  // Among other modes, and another mode by itself.
  expect(after("\x1b[?25;1007h")).toEqual([KEYS, true]);
  expect(after("\x1b[?25l")).toEqual([KEYS, true]);
  expect(after("\x1b[?1007;25l")).toEqual([[], false]);
  expect(after("\x1b[?25h")).toEqual([[], false]);
  expect(after("\x1b[?1049l")).toEqual([[], true]);
});

test("the cursor keys are those that the program asked for", () => {
  const { after } = started();
  const [typed] = after("\x1b[?1049h\x1b[?1007h\x1b[?1h");
  expect(typed).toEqual(["\x1bOA\x1bOA", "\x1bOB"]);
});

test("a program that has the mouse gets the wheel, and no key of a finger", () => {
  const { after } = started();
  expect(after("\x1b[?1049h\x1b[?1000h")).toEqual([[], true]);
  expect(after("\x1b[?1007h")).toEqual([[], true]);
  expect(after("\x1b[?1000l")).toEqual([KEYS, true]);
});

test("a new picture ends the mode", () => {
  const { alternate, after } = started();
  expect(after("\x1b[?1007h\x1b[?1049h")).toEqual([KEYS, true]);
  alternate.begins();
  expect(after("")).toEqual([[], false]);
});

test("a program that has the mouse over the alternate screen gets a turn of the wheel for three rows of a finger", () => {
  const { alternate, after } = started();
  const turns = (...rows: number[]) => rows.map((by) => alternate.drawn(by) + 0);
  // The normal screen has a history, which the finger scrolls.
  after("\x1b[?1000h");
  expect(turns(9, -9)).toEqual([0, 0]);
  after("\x1b[?1049h");
  alternate.touched();
  expect(turns(1, 1, 1, 7, 2)).toEqual([0, 0, 1, 2, 1]);
  expect(turns(-1, -1, -1, -6)).toEqual([0, 0, -1, -2]);
  // Another finger begins anew.
  expect(turns(2)).toEqual([0]);
  alternate.touched();
  expect(turns(1, 2)).toEqual([0, 1]);
  // Nobody has the mouse any more.
  after("\x1b[?1000l");
  expect(turns(9, -9)).toEqual([0, 0]);
});
