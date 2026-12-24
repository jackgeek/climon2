// The terminal that draws a session: xterm.js, unmodified, set up so that it
// draws cells and does nothing else (ADR 0012, ADR 0021). Nothing it knows
// is read back but what the user typed and whether the user scrolled.
//
// The session daemon answers what a program asks its terminal. So this one
// answers nothing: each question it would answer is dropped as it is read,
// and so is what it says of the keyboard focus, which the web monitor hears
// in a `report`.
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import type { Screen } from "./showing";
import { KEYS, type Kind, POINTER } from "./typed";

/** The font of the page's stylesheet, and its size in CSS pixels. */
export const FONT = '"JetBrains Mono"';
export const FONT_SIZE = 15;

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
/** The operating-system commands that ask for a colour: of the palette, the text, the ground and the cursor. */
const COLOURS = [4, 10, 11, 12];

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
  /** The user pasted `text`, which has at least one character. */
  pasted(text: string): void;
  /** The user scrolled back from the newest output, or is there again. */
  scrolled(back: boolean): void;
};

export class Emulator implements Screen {
  readonly terminal: Terminal;
  private back = false;

  constructor(private readonly user: User) {
    this.terminal = new Terminal({
      // The one proposed interface used is the choice of character widths.
      allowProposedApi: true,
      altClickMovesCursor: false,
      drawBoldTextInBrightColors: false,
      fontFamily: `${FONT}, monospace`,
      fontSize: FONT_SIZE,
      scrollback: HISTORY,
      theme: { background: "#14161b" },
    });
    this.terminal.loadAddon(new Unicode11Addon());
    this.terminal.unicode.activeVersion = "11";
    this.answersNothing();
    this.hears();
  }

  private answersNothing(): void {
    const { parser } = this.terminal;
    const dropped = () => true;
    for (const question of QUESTIONS) {
      parser.registerCsiHandler(question, dropped);
    }
    for (const colour of COLOURS) {
      parser.registerOscHandler(colour, dropped);
    }
    parser.registerDcsHandler({ intermediates: "$", final: "q" }, dropped);
  }

  private hears(): void {
    const encoder = new TextEncoder();
    this.terminal.onData((text) => {
      if (!FOCUS.includes(text)) {
        this.user.typed(REPORT.test(text) ? POINTER : KEYS, encoder.encode(text));
      }
    });
    // The older form of a mouse report, whose characters are its bytes.
    this.terminal.onBinary((text) => {
      this.user.typed(POINTER, Uint8Array.from(text, (one) => one.charCodeAt(0)));
    });
    this.terminal.onScroll(() => this.follows());
  }

  /**
   * The user pasted `text`. xterm.js would bracket it by itself, so it is
   * told nothing. As typing does, this shows the newest output again.
   */
  pastes(text: string): void {
    if (text) {
      this.terminal.scrollToBottom();
      this.user.pasted(text);
    }
  }

  /** Says whether the user is scrolled back, when that changed. */
  private follows(): void {
    const { viewportY, baseY } = this.terminal.buffer.active;
    const back = viewportY < baseY;
    if (back !== this.back) {
      this.back = back;
      this.user.scrolled(back);
    }
  }

  begin(columns: number, rows: number, begun: () => void): void {
    const { terminal } = this;
    // What came before is drawn first, so that nothing of it comes after.
    terminal.write(CANCEL, () => {
      terminal.resize(columns, rows);
      // A program sets these two as modes, and a reset leaves them.
      terminal.options.convertEol = false;
      terminal.options.cursorBlink = false;
      terminal.reset();
      begun();
    });
  }

  draw(bytes: Uint8Array, drawn: () => void): void {
    this.terminal.write(bytes, drawn);
  }

  blank(): void {
    const { terminal } = this;
    this.begin(terminal.cols, terminal.rows, () => {});
    terminal.write(HIDE_CURSOR);
  }
}
