// The terminal that draws a session: xterm.js, unmodified, set up so that it
// draws cells and does nothing else (ADR 0012, ADR 0021). Nothing it knows
// is read back but what the user typed and where in its history the user is.
//
// The session daemon answers what a program asks its terminal. So this one
// answers nothing: each question it would answer is dropped as it is read,
// and so is what it says of the keyboard focus, which the web monitor hears
// in a `report`.
//
// The web monitor sends text and cell control and nothing else. This is the
// second layer behind it: given anything else all the same, it draws the
// text around it and does no more. It takes up no string, so it tells no
// title and makes no text a link, and it would open no link. As xterm.js
// comes it performs no window operation, and it is given no addon that
// copies, shows an image or finds addresses in text.
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import { Alternate } from "./alternate";
import { type Place, Reading } from "./reading";
import type { Screen } from "./showing";
import { KEYS, type Kind, POINTER } from "./typed";

/** The font of the page's stylesheet. Its size is the user's to choose (`sizes`). */
export const FONT = '"JetBrains Mono"';

/**
 * How many rows of history it holds: the most that `history.max_rows` can
 * have the web monitor keep of a session.
 */
const HISTORY = 100_000;

/** The control sequences that ask the terminal something: attributes, status, a mode. */
const QUESTIONS = [
  { final: "c" },
  { prefix: ">", final: "c" },
  { final: "n" },
  { prefix: "?", final: "n" },
  { intermediates: "$", final: "p" },
  { prefix: "?", intermediates: "$", final: "p" },
];
/**
 * The operating-system commands that xterm.js has a use for. Each is dropped:
 * a title (0 to 2), a link (8), and a colour, asked for or set (4, 10 to 12)
 * or put back (104, 110 to 112). It has no use for any other string.
 */
const COMMANDS = [0, 1, 2, 4, 8, 10, 11, 12, 104, 110, 111, 112];
/** What xterm.js asks before it opens a link. No text is one, and this opens nothing. */
const NO_LINKS = { activate: () => {} };

/** Ends whatever sequence or character the terminal is in the middle of. */
const CANCEL = Uint8Array.of(0x18);
const HIDE_CURSOR = "\x1b[?25l";

/** What it says when the keyboard focus comes and goes. */
const FOCUS = ["\x1b[I", "\x1b[O"];
/** A mouse report in the form that has no limit on the size. No key makes one. */
const REPORT = /^\x1b\[<\d+;\d+;\d+[Mm]$/;

/** What becomes of what the user does in the terminal. */
export type User = {
  /** The user typed `input`, or the mouse reported it. */
  typed(kind: Kind, input: Uint8Array): void;
  /** The user made `text` with no key press. Whether it is for the session. */
  made(text: string): boolean;
  /** Whether the next character that the user makes is a key, and no part of a word. */
  awaits(): boolean;
  /** The user pasted `text`, which has at least one character. */
  pasted(text: string): void;
  /** The user pressed Ctrl+Break. */
  breaks(): void;
  /** The user is at another place of the session. */
  reads(place: Place): void;
};

export class Emulator implements Screen {
  readonly terminal: Terminal;
  /** Where in the session's history the user is, and what moves them there. */
  readonly reading: Reading;
  /** What the wheel and a finger do over the alternate screen. */
  readonly alternate: Alternate;

  constructor(private readonly user: User) {
    this.terminal = new Terminal({
      // The one proposed interface used is the choice of character widths.
      allowProposedApi: true,
      altClickMovesCursor: false,
      drawBoldTextInBrightColors: false,
      fontFamily: `${FONT}, monospace`,
      linkHandler: NO_LINKS,
      scrollback: HISTORY,
      theme: { background: "#14161b" },
    });
    this.terminal.loadAddon(new Unicode11Addon());
    this.terminal.unicode.activeVersion = "11";
    this.reading = new Reading(this.terminal, HISTORY, (place) => this.user.reads(place));
    this.alternate = new Alternate(this.terminal);
    this.drawsOnly();
    this.hears();
  }

  private drawsOnly(): void {
    const { parser } = this.terminal;
    const dropped = () => true;
    for (const question of QUESTIONS) {
      parser.registerCsiHandler(question, dropped);
    }
    for (const command of COMMANDS) {
      parser.registerOscHandler(command, dropped);
    }
    parser.registerDcsHandler({ intermediates: "$", final: "q" }, dropped);
    // A program that resets its terminal begins anew too. xterm.js resets.
    parser.registerEscHandler({ final: "c" }, () => {
      this.anew();
      this.reading.clears();
      return false;
    });
  }

  private hears(): void {
    const encoder = new TextEncoder();
    this.terminal.onData((text) => {
      if (!FOCUS.includes(text)) {
        this.typed(REPORT.test(text) ? POINTER : KEYS, encoder.encode(text));
      }
    });
    // The older form of a mouse report, whose characters are its bytes.
    this.terminal.onBinary((text) => {
      this.typed(POINTER, Uint8Array.from(text, (one) => one.charCodeAt(0)));
    });
  }

  private typed(kind: Kind, input: Uint8Array): void {
    this.reading.typed();
    this.user.typed(kind, input);
  }

  /** The user made `text` with no key press, as with an on-screen keyboard. */
  makes(text: string): void {
    if (this.user.made(text)) {
      this.terminal.input(text);
    }
  }

  /** Sends `keys`, which the page read in place of the terminal. What was typed before them can be corrected no more. */
  types(keys: string): void {
    const { terminal } = this;
    (terminal.textarea as HTMLTextAreaElement).value = "";
    terminal.input(keys);
  }

  /** Whether the next character that the user makes is a key. */
  get awaits(): boolean {
    return this.user.awaits();
  }

  /**
   * Has the document and then the terminal hear `press`, which the page made.
   * Its Alt is Alt on a Mac too, where xterm.js has Option give characters.
   * Whether nothing took it.
   */
  presses(press: KeyboardEvent): boolean {
    const { options, textarea } = this.terminal;
    options.macOptionIsMeta = true;
    const free = (textarea as HTMLTextAreaElement).dispatchEvent(press);
    options.macOptionIsMeta = false;
    return free;
  }

  /**
   * The user pasted `text`. xterm.js would bracket it by itself, so it is
   * told nothing. As typing does, this shows the newest output again. In a
   * picture that takes no input it does nothing.
   */
  pastes(text: string): void {
    if (text && !this.terminal.options.disableStdin) {
      this.reading.typed();
      this.reading.latest();
      this.user.pasted(text);
    }
  }

  /**
   * The user pressed Ctrl+Break, for which xterm.js has no input. It does
   * what a key does here besides: this shows the newest output again, the
   * selection ends, and what was typed before can be corrected no more. In a
   * picture that takes no input it does nothing.
   */
  breaks(): void {
    const { terminal, reading } = this;
    if (!terminal.options.disableStdin) {
      (terminal.textarea as HTMLTextAreaElement).value = "";
      terminal.clearSelection();
      reading.typed();
      reading.latest();
      this.user.breaks();
    }
  }

  /** Nothing that was set or done in the picture before counts any more. */
  private anew(): void {
    this.reading.begins();
    this.alternate.begins();
  }

  begin(columns: number, rows: number, begun: () => void): void {
    const { terminal } = this;
    // What came before is drawn first, so that nothing of it comes after.
    terminal.write(CANCEL, () => {
      terminal.resize(columns, rows);
      // A program sets these two as modes, and a reset leaves them.
      terminal.options.convertEol = false;
      terminal.options.cursorBlink = false;
      // The reset tells where the user reads, which is the new picture's.
      this.anew();
      terminal.reset();
      begun();
    });
  }

  draw(bytes: Uint8Array, drawn: () => void): void {
    this.terminal.write(bytes, () => {
      this.reading.draws();
      drawn();
    });
  }

  /** Draws the text `pixels` CSS pixels large. The cells stay as many as they are, and the user where they read. */
  sizes(pixels: number): void {
    this.reading.keeps(() => {
      this.terminal.options.fontSize = pixels;
    });
  }

  freeze(frozen: boolean): void {
    // What is typed then goes nowhere, and leaves the user where they read.
    this.terminal.options.disableStdin = frozen;
  }

  blank(): void {
    const { terminal } = this;
    this.begin(terminal.cols, terminal.rows, () => {});
    terminal.write(HIDE_CURSOR);
  }
}
