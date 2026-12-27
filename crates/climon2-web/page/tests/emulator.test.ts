// The page's terminal as the page sets it up: the pinned xterm.js itself,
// with no document to draw in. What is drawn is the Page layer's
// (crates/climon2-e2e/browser/tests/terminal.spec.ts); here is what the
// terminal says, and what of one picture reaches the next. The terminal
// works in turns of its own, which come when the test moves the clock.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { readFileSync } from "node:fs";
import { Emulator, FONT } from "../src/emulator";
import { KEYS } from "../src/typed";

beforeEach(() => {
  jest.useFakeTimers();
});

afterEach(() => {
  jest.useRealTimers();
});

const encoder = new TextEncoder();

function started(awaits = false) {
  /** What it said, in order: input as its kind and text, and each new place of the user. */
  const said: unknown[] = [];
  const emulator = new Emulator({
    typed: (kind, input) => said.push([kind, String.fromCharCode(...input)]),
    made: (text) => text !== "used up",
    awaits: () => awaits,
    pasted: (text) => said.push(["pasted", text]),
    breaks: () => said.push("break"),
    reads: ({ back, older }) => said.push(older ? "older" : back),
  });
  const { terminal } = emulator;
  return {
    emulator,
    terminal,
    said: () => said.splice(0),
    /** Draws `output`: text, or bytes. */
    draws(output: string | Uint8Array) {
      const bytes = typeof output === "string" ? encoder.encode(output) : output;
      emulator.draw(bytes, () => {});
      jest.runAllTimers();
    },
    begins(columns: number, rows: number) {
      let begun = false;
      emulator.begin(columns, rows, () => {
        begun = true;
      });
      jest.runAllTimers();
      expect(begun).toBe(true);
    },
    /** The rows that a user sees, without the blanks at their ends. */
    rows(): string[] {
      const { active } = terminal.buffer;
      return Array.from({ length: terminal.rows }, (_, row) =>
        (active.getLine(active.viewportY + row)?.translateToString() ?? "").trimEnd(),
      );
    },
    cursor: () => [terminal.buffer.active.cursorY, terminal.buffer.active.cursorX],
  };
}

test("a picture is blank, at its size, and nothing of the one before is in it", () => {
  // Each leaves the terminal in the middle of something, or in a mode.
  const before = [
    "\x1b[31",
    "\x1b",
    "\x1b[?1049h",
    "\x1b[2;3r\x1b[?6h",
    "\x1b[4h",
    "\x1b[?7l",
    "\x1b(0",
    "\x1b[20h",
    "\x1b[?12h",
    "\x1b[3g",
    "\x1b]2;a title",
    "\x1bPq",
    // Without a cancel, the next one would repeat this character.
    "R",
    Uint8Array.of(0xe2, 0x82),
  ];
  for (const left of before) {
    const { begins, draws, rows, cursor, terminal } = started();
    begins(20, 5);
    draws("one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    draws(left);
    begins(12, 4);
    expect(rows()).toEqual(["", "", "", ""]);
    expect([terminal.cols, terminal.rows, terminal.buffer.active.length]).toEqual([12, 4, 4]);
    expect(terminal.options.cursorBlink).toBe(false);
    // A tab, a line feed alone, a wrap at the last cell of the last row, and
    // a character printed over a blank one.
    draws("\x1b[2b\x1b[Hqx\ty\nz\x1b[4;12Hab\x1b[HI\x1b[2Hq");
    expect(rows()).toEqual(["I        z", "q", "           a", "b"]);
    expect(cursor()).toEqual([1, 1]);
  }
});

test("what comes before a picture begins is drawn before it, and what comes after it into it", () => {
  const { emulator, rows, terminal } = started();
  const order: string[] = [];
  emulator.draw(encoder.encode("old"), () => order.push(`drawn at ${terminal.cols}`));
  emulator.begin(30, 4, () => order.push("begun"));
  emulator.draw(encoder.encode("new"), () => order.push(`drawn at ${terminal.cols}`));
  expect(order).toEqual([]);
  jest.runAllTimers();
  expect(order).toEqual(["drawn at 80", "begun", "drawn at 30"]);
  expect(rows()).toEqual(["new", "", "", ""]);
});

test("it is set up to draw cells as the program chose them, in the page's font", () => {
  expect(FONT).toBe('"JetBrains Mono"');
  expect(started().terminal.options).toMatchObject({
    // A click is no key, and bold text keeps its colour.
    altClickMovesCursor: false,
    drawBoldTextInBrightColors: false,
    fontFamily: '"JetBrains Mono", monospace',
    theme: { background: "#14161b" },
  });
});

test("WUI-13: the text takes another size, and the user stays on the rows they read", () => {
  const { emulator, terminal, begins, draws, rows, said } = started();
  begins(20, 3);
  draws("1\r\n2\r\n3\r\n4\r\n5\r\n6");
  emulator.reading.by(-2);
  said();
  emulator.sizes(22);
  expect(terminal.options.fontSize).toBe(22);
  expect([rows(), said()]).toEqual([["2", "3", "4"], []]);
});

test("a blank screen has the size it had, and nothing in it", () => {
  const { emulator, begins, draws, rows, said } = started();
  begins(20, 3);
  draws("text");
  emulator.blank();
  jest.runAllTimers();
  expect(rows()).toEqual(["", "", ""]);
  expect(said()).toEqual([]);
  // Nothing marks a place to type at. Drawing it is the Page layer's.
  const { coreService } = (emulator.terminal as never as { _core: Core })._core;
  expect(coreService.isCursorHidden).toBe(true);
});

test("WLIM-06: a picture that came with none of its history says so, until its program begins anew", () => {
  const { emulator, begins, draws, said } = started();
  emulator.reading.omits(true);
  begins(20, 3);
  expect(said()).toEqual([]);
  draws("screen");
  expect(said()).toEqual(["older"]);
  // A reset clears the history of a session too, so there is no older one.
  draws("\x1bcreset");
  expect(said()).toEqual([false]);
  begins(20, 3);
  draws("screen");
  expect(said()).toEqual(["older"]);
  // The next picture may have all of its history: nothing is said of it yet.
  begins(20, 3);
  expect(said()).toEqual([false]);
});

/** What these tests read of the emulator that it has no interface for. */
type Core = {
  coreService: { isCursorHidden: boolean };
  _inputHandler: { _parser: { currentState: number } };
};

test("each character takes the cells that Unicode 11 gives it", () => {
  const { begins, draws, cursor } = started();
  begins(20, 3);
  for (const [text, cells] of [
    ["a", 1],
    ["界", 2],
    ["😀", 2],
    // Wide since Unicode 9, 9 and 11: older tables have them narrow.
    ["🤖", 2],
    ["⚡", 2],
    ["🥰", 2],
    ["e\u0301", 1],
    // Each character by itself, as the monitor library's model has them.
    ["👩\u200d💻", 4],
  ] as const) {
    draws(`\x1b[H${text}`);
    expect([text, ...cursor()]).toEqual([text, 0, cells]);
  }
});

test("keys, and mouse reports in both their forms, are told as what they are", () => {
  const { terminal, said, begins } = started();
  begins(20, 3);
  const keys = ["a", "\x1b[A", "é界", "\x1b[<", "x\x1b[<0;1;1M", "\x1b[<0;1;1Mx", "\x1b[<0;1M"];
  for (const key of keys) {
    terminal.input(key);
    expect(said()).toEqual([[0, String.fromCharCode(...encoder.encode(key))]]);
  }
  for (const report of ["\x1b[<0;1;1M", "\x1b[<35;120;40m"]) {
    terminal.input(report);
    expect(said()).toEqual([[1, report]]);
  }
  // The keyboard focus is told in a report, and never as input.
  terminal.input("\x1b[I");
  terminal.input("\x1b[O");
  expect(said()).toEqual([]);
  const { coreService } = (terminal as never as { _core: Binary })._core;
  coreService.triggerBinaryEvent("\x1b[M\x20\xff\x80");
  expect(said()).toEqual([[1, "\x1b[M\x20\xff\x80"]]);
});

type Colours = { _inputHandler: { onColor(heard: (asked: unknown) => void): void } };

type Binary = { coreService: { triggerBinaryEvent(data: string): void } };

test("the user is scrolled back from the first row up to the newest output again", () => {
  const { terminal, said, begins, draws } = started();
  begins(20, 3);
  draws("1\r\n2\r\n3\r\n4\r\n5\r\n6");
  expect(said()).toEqual([]);
  terminal.scrollLines(-1);
  terminal.scrollLines(-1);
  expect(said()).toEqual([true]);
  terminal.scrollToBottom();
  expect(said()).toEqual([false]);
  // A new picture shows its newest output.
  terminal.scrollLines(-1);
  begins(20, 3);
  expect(said()).toEqual([true, false]);
});

test("a program that resets its terminal, and a new picture, end what was asked for before", () => {
  const { emulator, begins, draws, said, rows } = started();
  begins(20, 3);
  for (const anew of [() => draws("\x1bc"), () => begins(20, 3)]) {
    draws("1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[?1007h\x1b[?1049h");
    expect(emulator.alternate.leaves()).toBe(true);
    draws("\x1b[?1049l");
    emulator.reading.by(-1);
    draws("\x1b[3J");
    anew();
    expect(rows()).toEqual(["", "", ""]);
    expect(said()).toEqual([true, false]);
    draws("1\r\n2\r\n3\r\n4\r\n5\r\n6");
    emulator.reading.by(-1);
    draws("\r\n7");
    expect(said()).toEqual([true]);
    draws("\x1b[?1049h");
    expect(emulator.alternate.leaves()).toBe(false);
    begins(20, 3);
    said();
  }
});

test("what is typed, reported and pasted over the alternate screen leads the normal one to its newest output", () => {
  const { emulator, terminal, said, begins, draws, rows } = started();
  begins(20, 3);
  draws("1\r\n2\r\n3\r\n4\r\n5");
  const { coreService } = (terminal as never as { _core: Binary })._core;
  Object.defineProperty(terminal, "textarea", { value: { value: "" } });
  for (const types of [
    () => terminal.input("k"),
    () => coreService.triggerBinaryEvent("\x1b[M\x20\xff\x80"),
    () => emulator.pastes("text"),
    () => emulator.breaks(),
  ]) {
    emulator.reading.by(-1);
    draws("\x1b[?1049h");
    types();
    draws("\x1b[?1049l");
    expect(rows()).toEqual(["3", "4", "5"]);
    said();
    // Without that it stays where the user left it.
    emulator.reading.by(-1);
    draws("\x1b[?1049h\x1b[?1049l");
    expect(rows()).toEqual(["2", "3", "4"]);
    emulator.reading.latest();
  }
});

test("a paste is told as it is, whatever the program asked, and shows the newest output", () => {
  const { emulator, terminal, said, begins, draws } = started();
  begins(20, 3);
  draws("\x1b[?2004h1\r\n2\r\n3\r\n4");
  terminal.scrollLines(-1);
  emulator.pastes("a\nb");
  expect(said()).toEqual([true, false, ["pasted", "a\nb"]]);
  terminal.scrollLines(-1);
  emulator.pastes("");
  expect(said()).toEqual([true]);
});

test("Ctrl+Break is told once, shows the newest output, and ends the selection and the text that can be corrected", () => {
  const { emulator, terminal, said, begins, draws } = started();
  const textarea = { value: "typed before" };
  Object.defineProperty(terminal, "textarea", { value: textarea });
  const cleared = jest.spyOn(terminal, "clearSelection").mockImplementation(() => {});
  begins(20, 3);
  draws("1\r\n2\r\n3\r\n4");
  terminal.scrollLines(-1);
  said();
  emulator.breaks();
  expect(said()).toEqual([false, "break"]);
  expect(textarea.value).toBe("");
  expect(cleared).toHaveBeenCalledTimes(1);
  // In a picture that takes no input it does nothing.
  emulator.freeze(true);
  textarea.value = "still there";
  emulator.breaks();
  expect(said()).toEqual([]);
  expect(textarea.value).toBe("still there");
  expect(cleared).toHaveBeenCalledTimes(1);
});

test("history is held up to the most rows a session can have", () => {
  const { terminal, begins, draws } = started();
  begins(20, 3);
  draws("x\n".repeat(100_010));
  expect(terminal.buffer.active.baseY).toBe(100_000);
});

test("nothing a program asks is answered, whatever sequence it asks with", () => {
  const { terminal, said, begins, draws } = started();
  begins(20, 3);
  const finals = Array.from({ length: 0x7f - 0x40 }, (_, at) => String.fromCharCode(0x40 + at));
  const between = Array.from({ length: 0x10 }, (_, at) => String.fromCharCode(0x20 + at));
  const parameters = ["", "0", "1", "4", "5", "6", "14", "16", "18", "25", "1;2"];
  for (const prefix of ["", "?", ">", "<", "="]) {
    for (const parameter of parameters) {
      for (const intermediate of ["", ...between]) {
        draws(finals.map((final) => `\x1b[${prefix}${parameter}${intermediate}${final}`).join(""));
        expect([prefix, parameter, intermediate, said()]).toEqual([prefix, parameter, intermediate, []]);
      }
    }
  }
  for (const intermediate of ["", ...between]) {
    draws(finals.concat([..."0123456789:;<=>?"]).map((final) => `\x1b${intermediate}${final}\x18`).join(""));
    expect(said()).toEqual([]);
  }
  for (const setting of ['"q', '"p', "r", "m", " q", "x"]) {
    draws(`\x1bP$q${setting}\x1b\\`);
  }
  // Only a terminal in a document knows its colours and answers for them, so
  // here is held that the question is never taken up.
  const { _inputHandler } = (terminal as never as { _core: Colours })._core;
  let taken = 0;
  _inputHandler.onColor(() => {
    taken += 1;
  });
  for (const colour of ["4;1", "10", "11", "12"]) {
    draws(`\x1b]${colour};?\x07`);
  }
  expect(taken).toBe(0);
  draws("\x05");
  expect(said()).toEqual([]);
});

test("what passes the browser filter never has the emulator read a string", () => {
  // crates/climon2-web/src/filter.rs writes the file from what the filter
  // passes, and fails when the two differ.
  const passed = readFileSync(`${import.meta.dir}/filtered.txt`, "utf8").trim().split("\n");
  expect(passed.length).toBeGreaterThan(100);
  const { terminal, begins, draws } = started();
  begins(20, 3);
  const parser = (terminal as never as { _core: Core })._core._inputHandler._parser;
  const after = (output: string | Uint8Array) => {
    draws("\x18");
    draws(output);
    return parser.currentState;
  };
  const ground = after("x");
  const inText = (state: number) => state === ground;
  // The control: the emulator is seen to read each kind of string.
  const strings = ["\x1b]0;t", "\x1bPq", "\x1b_G", "\x1b^p", "\x1bXs", "\x9d0;t"].map(after);
  expect(strings.some(inText)).toBe(false);
  const read = new Set(strings);
  for (const line of passed) {
    const bytes = Uint8Array.fromHex(line);
    draws("\x18");
    for (let at = 0; at < bytes.length; at += 1) {
      draws(bytes.slice(at, at + 1));
      expect([line, at, read.has(parser.currentState)]).toEqual([line, at, false]);
    }
  }
});

test("a frozen picture keeps the user's place, and takes nothing typed or pasted", () => {
  const { emulator, terminal, begins, draws, rows, said } = started();
  begins(10, 2);
  draws("one\r\ntwo\r\nthree\r\nfour");
  emulator.freeze(true);
  emulator.reading.by(-1);
  said();
  terminal.input("k");
  emulator.pastes("text");
  expect(said()).toEqual([]);
  expect(rows()).toEqual(["two", "three"]);
  emulator.freeze(false);
  terminal.input("k");
  emulator.pastes("text");
  expect(said()).toEqual([false, [KEYS, "k"], ["pasted", "text"]]);
});

test("a text that no key made is typed, unless a command had it, and so are keys that the page read", () => {
  const { emulator, terminal, said } = started();
  const textarea = { value: "typed before" };
  Object.defineProperty(terminal, "textarea", { value: textarea });
  emulator.makes("used up");
  expect(said()).toEqual([]);
  emulator.makes("é");
  expect(textarea.value).toBe("typed before");
  emulator.types("\x1d");
  expect(textarea.value).toBe("");
  // The characters of its bytes.
  expect(said()).toEqual([
    [KEYS, "\xc3\xa9"],
    [KEYS, "\x1d"],
  ]);
});

test("a press that the page made is heard with Alt as Alt, and it is told whether anything took it", () => {
  const { emulator, terminal } = started();
  const heard: unknown[] = [];
  const press = { key: "x" } as KeyboardEvent;
  for (const free of [true, false]) {
    const textarea = {
      dispatchEvent(event: Event) {
        heard.push([event, terminal.options.macOptionIsMeta]);
        return free;
      },
    };
    Object.defineProperty(terminal, "textarea", { value: textarea, configurable: true });
    expect(emulator.presses(press)).toBe(free);
    expect(terminal.options.macOptionIsMeta).toBe(false);
  }
  expect(heard).toEqual([
    [press, true],
    [press, true],
  ]);
});

test("the user's part says whether the next character is a key", () => {
  expect([started(true).emulator.awaits, started(false).emulator.awaits]).toEqual([true, false]);
});
