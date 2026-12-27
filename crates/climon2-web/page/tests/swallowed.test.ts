// What the page's terminal does with output that asks for something outside
// its grid (#1378; WTERM-02 of the web monitor acceptance documents). The
// web monitor sends none of it (crates/climon2-web/src/filter.rs). The page
// is the second layer, so here it is given directly: a title, a link, a
// clipboard write, an image, a window operation, a question, and any other
// string, each as an escape and in its one-byte form. Only text and cell
// control come of it. What a user then sees and can open is the Page
// layer's (crates/climon2-e2e/browser/tests/swallowed.spec.ts).
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Terminal } from "@xterm/xterm";
import { Emulator } from "../src/emulator";

beforeEach(() => {
  jest.useFakeTimers();
});

afterEach(() => {
  jest.useRealTimers();
});

const encoder = new TextEncoder();

/** Has `terminal` read `output`, which takes turns of the test's clock. */
function reads(terminal: Terminal, output: string): void {
  terminal.write(encoder.encode(output));
  jest.runAllTimers();
}

function started() {
  /** What it said: input, a paste, and each new place of the user. */
  const said: unknown[] = [];
  const emulator = new Emulator({
    typed: (kind, input) => said.push([kind, String.fromCharCode(...input)]),
    made: () => true,
    awaits: () => false,
    pasted: (text) => said.push(["paste", text]),
    breaks: () => said.push("break"),
    reads: (place) => said.push(place),
  });
  const { terminal } = emulator;
  emulator.begin(20, 3, () => {});
  jest.runAllTimers();
  /** The titles it told. Nothing in the page listens for one. */
  const titles: string[] = [];
  terminal.onTitleChange((title) => titles.push(title));
  return {
    terminal,
    titles,
    said: () => said.splice(0),
    draws: (output: string) => reads(terminal, output),
    /** The rows that a user sees, without the blanks at their ends. */
    rows(): string[] {
      const { active } = terminal.buffer;
      return Array.from({ length: terminal.rows }, (_, row) =>
        (active.getLine(row)?.translateToString() ?? "").trimEnd(),
      );
    },
  };
}

/** How a string starts, as an escape and as one byte: a command, a device's, an application's, a private one, a start. */
const COMMAND = ["\x1b]", "\x9d"];
const DEVICE = ["\x1bP", "\x90"];
const APPLICATION = ["\x1b_", "\x9f"];
const PRIVATE = ["\x1b^", "\x9e"];
const START = ["\x1bX", "\x98"];
/** How a string ends. A bell ends a command alone. */
const ENDS = ["\x1b\\", "\x9c"];
const BELL = "\x07";
/** How a control sequence starts. */
const CONTROL = ["\x1b[", "\x9b"];

/** Every way to write a string that starts one of `starts` and holds `content`. */
function strings(starts: string[], content: string): string[] {
  const ends = starts === COMMAND ? [...ENDS, BELL] : ENDS;
  return starts.flatMap((start) => ends.map((end) => `${start}${content}${end}`));
}

/** What these tests read of xterm.js that it has no interface for. */
type Core = {
  _inputHandler: {
    onColor(heard: (asked: unknown) => void): void;
    _parser: {
      identToString(identifier: number): string;
      _oscParser: { _handlers: Record<string, { end(success: boolean): unknown }[]> };
      _dcsParser: { _handlers: Record<string, { unhook(success: boolean): unknown }[]> };
    };
  };
  _oscLinkService: { getLinkData(link: number): unknown };
};

const core = (terminal: Terminal) => (terminal as never as { _core: Core })._core;

/**
 * Watches the handlers that xterm.js itself has for strings, which are the
 * first of each kind, and has `terminal` read a string for each. Returns
 * the kinds that xterm.js took up: `osc 2` is command 2, `dcs $q` the
 * device string that starts `$q`.
 */
function takenUp(terminal: Terminal): string[] {
  const parser = core(terminal)._inputHandler._parser;
  // xterm.js as it comes knows which handlers are its own.
  const own = core(new Terminal())._inputHandler._parser;
  const taken: string[] = [];
  for (const [command, handlers] of Object.entries(own._oscParser._handlers)) {
    for (const handler of parser._oscParser._handlers[command].slice(0, handlers.length)) {
      const end = handler.end.bind(handler);
      handler.end = (success) => {
        if (success) {
          taken.push(`osc ${command}`);
        }
        return end(success);
      };
    }
    reads(terminal, `\x1b]${command};1;?\x07`);
  }
  for (const [identifier, handlers] of Object.entries(own._dcsParser._handlers)) {
    const starts = parser.identToString(Number(identifier));
    for (const handler of parser._dcsParser._handlers[identifier].slice(0, handlers.length)) {
      const unhook = handler.unhook.bind(handler);
      handler.unhook = (success) => {
        if (success) {
          taken.push(`dcs ${starts}`);
        }
        return unhook(success);
      };
    }
    reads(terminal, `\x1bP${starts}m\x1b\\`);
  }
  return taken;
}

test("xterm.js takes up no string, of all the kinds it has a use for", () => {
  // The control: as it comes, it takes up each, and these are the kinds.
  expect(takenUp(new Terminal({ allowProposedApi: true }))).toEqual([
    "osc 0",
    "osc 1",
    "osc 2",
    "osc 4",
    "osc 8",
    "osc 10",
    "osc 11",
    "osc 12",
    "osc 104",
    "osc 110",
    "osc 111",
    "osc 112",
    "dcs $q",
  ]);
  const { terminal, said } = started();
  expect(takenUp(terminal)).toEqual([]);
  expect(said()).toEqual([]);
});

test("no title is told, set or put back", () => {
  const { draws, titles, rows } = started();
  for (const command of [0, 1, 2]) {
    for (const title of strings(COMMAND, `${command};TITLE`)) {
      draws(title);
    }
  }
  // A title is kept, and the one kept is put back.
  for (const control of CONTROL) {
    draws(`${control}22t${control}22;0t${control}22;2t\x1b]2;OTHER\x07${control}23t${control}23;2t`);
  }
  expect(titles).toEqual([]);
  expect(rows()).toEqual(["", "", ""]);
});

test("no text is made a link, and a link would open nothing", () => {
  const { terminal, draws, rows } = started();
  const links = [...strings(COMMAND, "8;;https://link.invalid/"), "\x1b]8;id=1;https://link.invalid/\x07"];
  for (const link of links) {
    draws(`\x1b[H${link}LINKED\x1b]8;;\x07 https://link.invalid/`);
    expect(rows()).toEqual(["LINKED https://link.", "invalid/", ""]);
  }
  // xterm.js numbers the links it holds from 1.
  expect(core(terminal)._oscLinkService.getLinkData(1)).toBeUndefined();
  // The control: as it comes, it holds the link.
  const plain = new Terminal({ allowProposedApi: true });
  reads(plain, "\x1b]8;;https://link.invalid/\x07LINKED");
  expect(core(plain)._oscLinkService.getLinkData(1)).toBeDefined();

  // Were text a link all the same, xterm.js would ask this before it opens
  // one, and only for an address of the web.
  const { linkHandler } = terminal.options;
  expect(linkHandler).toEqual({ activate: expect.any(Function) });
  const opened = linkHandler?.activate(new Event("click") as MouseEvent, "https://link.invalid/", {
    start: { x: 1, y: 1 },
    end: { x: 6, y: 1 },
  });
  expect(opened).toBeUndefined();
});

test("a window operation changes nothing and is not answered", () => {
  const { terminal, draws, said, titles } = started();
  expect(terminal.options.windowOptions).toEqual({});
  for (const control of CONTROL) {
    for (let operation = 0; operation <= 30; operation += 1) {
      draws(["", ";0", ";1", ";2", ";40;100"].map((rest) => `${control}${operation}${rest}t`).join(""));
    }
    // 132 columns, and 80 again.
    draws(`${control}?3h${control}?3l`);
  }
  expect([terminal.cols, terminal.rows]).toEqual([20, 3]);
  expect(said()).toEqual([]);
  expect(titles).toEqual([]);
});

test("a question in its one-byte form is not answered either", () => {
  const { terminal, draws, said } = started();
  let colours = 0;
  core(terminal)._inputHandler.onColor(() => {
    colours += 1;
  });
  draws("c >c =c 5n 6n ?6n 4$p ?25$p 14t 16t 18t 21t".split(" ").map((asked) => `\x9b${asked}`).join(""));
  for (const setting of ['"q', '"p', "r", "m", " q"]) {
    draws(`\x90$q${setting}\x9c`);
  }
  for (const colour of ["4;1", "10", "11", "12"]) {
    draws(`\x9d${colour};?\x9c\x9d${colour};?\x07`);
  }
  expect(said()).toEqual([]);
  expect(colours).toBe(0);
});

test("of any string only the text around it is drawn", () => {
  const all = [
    // A title, a link, a folder, a notice, a colour, a font, a clipboard
    // write, a mark of the shell's, an image, and a command with no number.
    ...["0;T", "2;T", "8;;https://link.invalid/", "7;file:///tmp", "9;NOTICE", "777;notify;A;B"].flatMap(
      (content) => strings(COMMAND, content),
    ),
    ...["4;1;#ff0000", "10;#ff0000", "11;#ff0000", "12;#ff0000", "104", "110", "111", "112"].flatMap(
      (content) => strings(COMMAND, content),
    ),
    ...["50;FONT", "52;c;Q0xJUC1PVVQ=", "52;c;?", "133;A", "1337;File=inline=1:SU1BR0UtT1VU", "", "x"].flatMap(
      (content) => strings(COMMAND, content),
    ),
    // An image, a setting, a name of the terminal's, and one of no known kind.
    ...["q#0;2;0;0;0#0~~@@vv@@~~$", "$qm", "+q544e", "1000pTEXT", "TEXT"].flatMap((content) =>
      strings(DEVICE, content),
    ),
    ...strings(APPLICATION, "Gf=24,s=1,v=1;AAAA"),
    ...strings(PRIVATE, "TEXT"),
    ...strings(START, "TEXT"),
  ];
  expect(all.length).toBe(21 * 6 + 8 * 4);
  const { draws, rows, said, titles } = started();
  for (const string of all) {
    draws(`\x1b[2J\x1b[HA${string}B`);
    expect([string, ...rows()]).toEqual([string, "AB", "", ""]);
  }
  expect(said()).toEqual([]);
  expect(titles).toEqual([]);
});

test("a lone byte of a one-byte control, which is no character, starts nothing", () => {
  const { terminal, rows, said, titles } = started();
  for (let control = 0x80; control <= 0x9f; control += 1) {
    // Were it read as its control, a title, an answer or nothing would come of the rest.
    terminal.write(Uint8Array.of(control, ...encoder.encode("2;T\x07c\x1b\\\x1b[2K\r")));
    jest.runAllTimers();
    terminal.write(Uint8Array.of(control, ...encoder.encode("TEXT\x1b\\")));
    jest.runAllTimers();
    expect([control, ...rows()]).toEqual([control, "TEXT", "", ""]);
  }
  expect(said()).toEqual([]);
  expect(titles).toEqual([]);
});
