// Where the user reads a session, with the pinned xterm.js itself and no
// document. That the rows stay on the screen is the Page layer's
// (crates/climon2-e2e/browser/tests/scroll-back.spec.ts).
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Terminal } from "@xterm/xterm";
import { type Place, Reading } from "../src/reading";

beforeEach(() => {
  jest.useFakeTimers();
});

afterEach(() => {
  jest.useRealTimers();
});

/** How many rows of history the terminal keeps here. */
const HISTORY = 10;
const LIVE = { back: false, older: false };
const BACK = { back: true, older: false };
const OLDEST = { back: true, older: true };
/** At the newest output, which has no row of history before it but lost some. */
const BARE = { back: false, older: true };

function started() {
  const told: Place[] = [];
  const terminal = new Terminal({ allowProposedApi: true, cols: 20, rows: 3, scrollback: HISTORY });
  const reading = new Reading(terminal, HISTORY, (place) => told.push(place));
  return {
    terminal,
    reading,
    told: () => told.splice(0),
    draws(output: string) {
      terminal.write(output);
      jest.runAllTimers();
    },
    top: () => terminal.buffer.active.getLine(terminal.buffer.active.viewportY)?.translateToString(true),
  };
}

/** Rows that say their numbers, `from` the first `to` the last, each after a line end. */
function rows(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\n${from + at}`).join("");
}

test("output leaves the user on the rows they read, and the way back leads to the newest", () => {
  const { reading, told, draws, top } = started();
  draws(rows(1, 6));
  expect([told(), top()]).toEqual([[], "4"]);
  reading.by(-2);
  expect([told(), top()]).toEqual([[BACK], "2"]);
  draws(rows(7, 9));
  expect([told(), top()]).toEqual([[], "2"]);
  reading.by(1);
  expect([told(), top()]).toEqual([[], "3"]);
  reading.latest();
  expect([told(), top()]).toEqual([[LIVE], "7"]);
  draws(rows(10, 10));
  expect([told(), top()]).toEqual([[], "8"]);
  // One row on from the last row of history is the newest output too.
  reading.by(-1);
  reading.by(1);
  expect(told()).toEqual([BACK, LIVE]);
});

test("rows that fall off a full history leave the user at the oldest row there is, which says so", () => {
  const { reading, told, draws, top } = started();
  // One row short of full: nothing older was ever there.
  draws(rows(1, HISTORY + 1));
  reading.by(-HISTORY);
  expect([told(), top()]).toEqual([[BACK], ""]);
  reading.latest();
  told();
  draws(rows(12, 15));
  reading.by(-5);
  expect([told(), top()]).toEqual([[BACK], "8"]);
  draws(rows(16, 18));
  expect([told(), top()]).toEqual([[], "8"]);
  draws(rows(19, 24));
  expect([told(), top()]).toEqual([[OLDEST], "12"]);
  reading.by(1);
  expect([told(), top()]).toEqual([[BACK], "13"]);
  reading.latest();
  expect(told()).toEqual([LIVE]);
});

test("a history that came without its older rows says so at its oldest", () => {
  const { reading, terminal, told, draws } = started();
  reading.omits(true);
  draws(rows(1, 6));
  expect(told()).toEqual([]);
  reading.by(-3);
  expect(told()).toEqual([BACK]);
  reading.by(-9);
  expect(told()).toEqual([OLDEST]);
  // It is told of the picture that is there, as soon as it is known.
  reading.omits(false);
  expect(told()).toEqual([BACK]);
  reading.omits(true);
  expect(told()).toEqual([OLDEST]);
  // With no history at all nothing is back.
  draws("\x1b[3J");
  expect([told(), terminal.buffer.normal.baseY]).toEqual([[LIVE], 0]);
});

test("WLIM-06: a picture that came with none of its history says so, once it is drawn", () => {
  const { reading, terminal, told, draws } = started();
  reading.omits(true);
  draws("screen");
  // It may be the picture before, or one whose history is still to come.
  expect(told()).toEqual([]);
  reading.draws();
  expect(told()).toEqual([BARE]);
  // The alternate screen has no history to miss.
  draws("\x1b[?1049h");
  expect(told()).toEqual([LIVE]);
  draws("\x1b[?1049l");
  expect(told()).toEqual([BARE]);
  // With a row of history there is somewhere to scroll to, and it is said there.
  draws(rows(1, 3));
  expect(told()).toEqual([LIVE]);
  reading.by(-1);
  expect(told()).toEqual([OLDEST]);
  reading.latest();
  told();
  // A new picture says nothing before it is drawn, nor when nothing was left out.
  reading.begins();
  terminal.reset();
  draws("next");
  expect(told()).toEqual([]);
  reading.omits(false);
  reading.draws();
  expect(told()).toEqual([]);
});

test("WLIM-06: a program that clears its history has no older one that is not shown", () => {
  const { reading, told, draws } = started();
  reading.omits(true);
  draws(rows(1, 6));
  reading.draws();
  reading.by(-9);
  expect(told()).toEqual([OLDEST]);
  draws("\x1b[H\x1b[2J\x1b[3J");
  expect(told()).toEqual([LIVE]);
  // The web monitor goes on saying it of the picture as it was sent.
  reading.omits(true);
  draws(rows(1, 6));
  reading.by(-9);
  expect(told()).toEqual([BACK]);
  reading.latest();
  told();
  // To erase the screen alone loses no history, and a new picture may lack some.
  reading.begins();
  draws("\x1b[2J");
  reading.by(-9);
  expect(told()).toEqual([OLDEST]);
});

test("the alternate screen has no history, and the normal screen is where it was after it", () => {
  const { reading, told, draws, top } = started();
  draws(rows(1, 6));
  reading.by(-2);
  told();
  draws("\x1b[?1049h\x1b[Hfull");
  expect([told(), top()]).toEqual([[LIVE], "full"]);
  // Neither way does it move, nor lose the place in the normal screen.
  reading.by(-1);
  reading.by(1);
  draws(rows(20, 30));
  expect([told(), top()]).toEqual([[], "28"]);
  draws("\x1b[?1049l");
  expect([told(), top()]).toEqual([[BACK], "2"]);
  draws(rows(7, 9));
  expect([told(), top()]).toEqual([[], "2"]);
});

test("typing into the alternate screen leaves the normal one at its newest output", () => {
  const { reading, told, draws, top } = started();
  draws(rows(1, 6));
  reading.by(-2);
  // Typing on the normal screen is xterm.js's to answer, and leaves nothing for later.
  reading.typed();
  draws("x");
  expect([told(), top()]).toEqual([[BACK], "2"]);
  draws("\x1b[?1049h");
  reading.typed();
  draws("more");
  expect(told()).toEqual([LIVE]);
  draws("\x1b[?1049l");
  expect([told(), top()]).toEqual([[], "4"]);
  // That was once, and typing over a normal screen at its newest output leaves nothing.
  draws("\x1b[?1049h");
  reading.typed();
  draws("\x1b[?1049l");
  reading.by(-2);
  draws(rows(7, 8));
  expect([told(), top()]).toEqual([[BACK], "2"]);
});

test("a program that clears its history takes the user to its newest output, there and later", () => {
  const { reading, told, draws, top } = started();
  // By itself, before more output, and with that output.
  for (const later of ["", rows(10, 19)]) {
    draws(`\x1bc${rows(1, 6)}`);
    reading.by(-2);
    expect(told()).toEqual([BACK]);
    draws(`\x1b[H\x1b[2J\x1b[3J${later}`);
    expect(told()).toEqual([LIVE]);
    draws(rows(20, 25));
    expect([told(), top()]).toEqual([[], "23"]);
    // That was once.
    reading.by(-2);
    draws(rows(26, 26));
    expect([told(), top()]).toEqual([[BACK], "21"]);
    reading.latest();
    told();
  }
  // To erase the screen alone, or the history from its newest output, asks for nothing.
  reading.by(-1);
  draws("\x1b[2J\x1b[J");
  expect(told()).toEqual([BACK]);
  reading.latest();
  draws(`\x1b[3J${rows(1, 6)}`);
  told();
  reading.by(-2);
  draws(rows(7, 7));
  expect(told()).toEqual([BACK]);
  // The alternate screen has no history to erase.
  draws("\x1b[?1049h\x1b[3J\x1b[?1049l");
  expect(told()).toEqual([LIVE, BACK]);
});

test("a new picture is not taken to its newest output for what was done in the one before", () => {
  const { reading, terminal, told, draws } = started();
  draws(rows(1, 6));
  reading.by(-2);
  draws("\x1b[3J");
  terminal.reset();
  reading.begins();
  draws(rows(1, 6));
  told();
  reading.by(-2);
  draws(rows(7, 7));
  expect(told()).toEqual([BACK]);
});

test("WUI-13: rows of another height leave the user on the rows they read, and tell nothing", () => {
  for (const back of [0, 2, 6]) {
    const { terminal, reading, told, draws, top } = started();
    draws(rows(1, 8));
    reading.by(-back);
    const [before, place] = [top(), told()];
    expect(place).toEqual(back ? [BACK] : []);
    /** Where the terminal is while its rows change, and each row it shows on the way. */
    const during: number[] = [];
    const ways: number[] = [];
    terminal.onScroll((row) => ways.push(row));
    reading.keeps(() => during.push(terminal.buffer.active.viewportY));
    // xterm.js takes the new height up only as it scrolls, so it must: from
    // the newest row, where it counted in the old one, to the oldest.
    expect(during).toEqual([terminal.buffer.active.baseY]);
    expect(ways).toContain(0);
    expect([top(), told()]).toEqual([before, []]);
    // What the user does next is told as ever.
    reading.by(-1);
    expect(told()).toEqual(back === 0 ? [BACK] : []);
    reading.latest();
    expect(told()).toEqual([LIVE]);
  }
});
