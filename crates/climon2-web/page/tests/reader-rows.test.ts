// What Screen reader mode gives a screen reader (WACC-06 of the web monitor
// acceptance documents; resolution #1141, items 6 to 11): which rows, when,
// and how often, and what the session's field says of the ways to them. The
// rows are those of the pinned xterm.js, which draws nothing without a
// document: the test says when it drew. The timers are Bun's fake ones.
import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { Command } from "../src/commands";
import { BLANK, PACE, ReaderRows, listed, ways } from "../src/reader-rows";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

/** Shows `picture`, and says when it is drawn. */
function started(picture: Pick<Terminal, "rows" | "buffer">) {
  const heard = new Set<() => void>();
  const source = {
    get rows() {
      return picture.rows;
    },
    buffer: picture.buffer,
    onRender(does: () => void) {
      heard.add(does);
      return { dispose: () => heard.delete(does) };
    },
  };
  const lists: (readonly string[])[] = [];
  return {
    rows: new ReaderRows(source as never, (list) => lists.push(list)),
    drawn: () => heard.forEach((does) => does()),
    /** How many listen to what is drawn. */
    listeners: () => heard.size,
    /** The lists that were given since the last call. */
    lists: () => lists.splice(0),
  };
}

/** A picture of two rows, of which `draws` writes the first at once. */
function redrawn() {
  const texts = ["", ""];
  const active = { viewportY: 0, getLine: (at: number) => ({ translateToString: () => texts[at] }) };
  const all = started({ rows: 2, buffer: { active } as never });
  return {
    ...all,
    draws(text: string) {
      texts[0] = text;
      all.drawn();
    },
  };
}

test("wacc_06: with the mode on it gives each row in sight as text, and a blank one as a blank", () => {
  const terminal = new Terminal({ allowProposedApi: true, cols: 20, rows: 3, scrollback: 10 });
  const { rows, drawn, lists } = started(terminal);
  const draws = (output: string) => {
    terminal.write(output);
    jest.advanceTimersByTime(PACE);
    drawn();
  };
  // A program may write blanks to the end of a row, and to all of one.
  draws("\x1b[31mone\x1b[0m  two   \r\n     \r\n漢字 é");
  rows.turns(true);
  expect(lists()).toEqual([["one  two", BLANK, "漢字 é"]]);
  expect(BLANK).toBe("\u00a0");
  draws("\r\nfour\r\nfive");
  expect(lists()).toEqual([["漢字 é", "four", "five"]]);
  // The user scrolled back, and then there is another number of rows.
  terminal.scrollLines(-2);
  draws("");
  expect(lists()).toEqual([["one  two", BLANK, "漢字 é"]]);
  terminal.resize(20, 5);
  draws("\x1b[2J\x1b[Hnew");
  expect(lists().at(-1)).toHaveLength(5);
});

test("wacc_06: a program that redraws without end changes the rows once a second, and the last picture is always given", () => {
  const { rows, draws, lists } = redrawn();
  rows.turns(true);
  expect(lists()).toEqual([[BLANK, BLANK]]);
  for (let frame = 0; frame < 50; frame += 1) {
    draws(`frame ${frame}.`);
  }
  jest.advanceTimersByTime(PACE - 1);
  expect(lists()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(lists()).toEqual([["frame 49.", BLANK]]);
  // It is as long until the next, though that was drawn at once.
  draws("frame 50.");
  jest.advanceTimersByTime(PACE - 1);
  expect(lists()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(lists()).toEqual([["frame 50.", BLANK]]);
  // Nothing was drawn since: nothing is read, and no timer is left.
  jest.advanceTimersByTime(PACE);
  expect(jest.getTimerCount()).toBe(0);
  jest.advanceTimersByTime(10 * PACE);
  expect(lists()).toEqual([]);
  // After a rest the first picture is given at once.
  draws("frame 51.");
  expect(lists()).toEqual([["frame 51.", BLANK]]);
});

test("wacc_06: with the mode off nothing listens, no timer runs and no row is given", () => {
  const { rows, draws, lists, listeners } = redrawn();
  draws("off");
  rows.turns(false);
  expect([listeners(), jest.getTimerCount(), lists()]).toEqual([0, 0, []]);
  rows.turns(true);
  rows.turns(true);
  expect([listeners(), lists().length]).toEqual([1, 1]);
  draws("late");
  // Off again with a picture that waits: it is not given, and the rows go.
  rows.turns(false);
  expect([listeners(), jest.getTimerCount(), lists()]).toEqual([0, 0, [[]]]);
  rows.turns(false);
  jest.advanceTimersByTime(PACE);
  expect(lists()).toEqual([]);
  // What waited does not count for the next time.
  rows.turns(true);
  expect(lists()).toEqual([["late", BLANK]]);
  jest.advanceTimersByTime(PACE);
  expect(lists()).toEqual([]);
});

test("wacc_06: the rows are given while the mode is on and a session's picture is in sight, live or kept", () => {
  const now = { screen_reader_mode: true };
  const selection = (view: string) => ({ selection: { view } as never, small: false });
  const views = ["live", "history", "placeholder", "empty", "too_large", "none"];
  expect(views.filter((view) => listed(now, selection(view)))).toEqual(["live", "history"]);
  expect(listed(now, { selection: undefined, small: false })).toBe(false);
  // The words that there is too little room lie over the session.
  expect(listed(now, { ...selection("live"), small: true })).toBe(false);
  expect(listed({ screen_reader_mode: false }, selection("live"))).toBe(false);
});

const command = (id: string, ...keys: string[]): Command => ({
  ...{ id, name: id, session: null, scope: "everywhere" },
  keys: keys.map((key) => ({ key, source: "default", warnings: [] })),
});
const NOW = { key_mode: "direct", screen_reader_mode: false } as const;
const bound = (...commands: Command[]) => ({ prefix: "Ctrl+5", commands });

test("wacc_06: the field says how to read the session, turn the mode on or off and leave, with the keys as they are pressed", () => {
  const bindings = bound(command("exit", "X"), command("palette", "Ctrl+P", "P"), command("focus.next", "Tab"));
  const read = "Select and copy, there, gives the session as text to read.";
  const [on, off] = ["on", "off"].map((turn) => `Toggle screen reader mode, there too, turns ${turn} the list of the rows on the screen.`);
  expect(ways(bindings, NOW)).toBe(`Ctrl+P opens the commands. ${read} ${on} Ctrl+5 then Tab leaves the session.`);
  expect(ways(bindings, { ...NOW, screen_reader_mode: true })).toBe(`Ctrl+P opens the commands. ${read} ${off} Ctrl+5 then Tab leaves the session.`);
  expect(ways(bindings, { ...NOW, key_mode: "prefixed" })).toBe(`Ctrl+5 then Ctrl+P opens the commands. ${read} ${on} Ctrl+5 then Tab leaves the session.`);
  const other = { prefix: "Ctrl+B", commands: [command("palette", "K"), command("focus.next", "Tab")] };
  expect(ways(other, NOW)).toBe(`Ctrl+B then K opens the commands. ${read} ${on} Ctrl+B then Tab leaves the session.`);
  // With no key of its own the palette has its button, which is outside the session.
  const unbound = bound(command("palette"), command("focus.next", "Tab"));
  expect(ways(unbound, NOW)).toBe(`Commands, outside the session, opens the commands. ${read} ${on} Ctrl+5 then Tab leaves the session.`);
  expect(ways(bound(command("palette", "Ctrl+P")), NOW)).toBe(`Ctrl+P opens the commands. ${read} ${on}`);
  // Nothing is said before the keys are known.
  expect(ways(undefined, NOW)).toBe("");
});
