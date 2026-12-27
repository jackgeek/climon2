// The wheel and the finger over the alternate screen, which has no history
// and never uncovers that of the normal screen. There they are the cursor
// keys, one a row, and only where the program asked for that ("alternate
// scroll", mode 1007), as in the TUI monitor. xterm.js makes them keys for
// every program, and does not know the mode.
import type { Terminal } from "@xterm/xterm";

const ALTERNATE_SCROLL = 1007;

/** How many rows of the finger are one turn of the wheel: most programs scroll by as many for it. */
const TURN = 3;

export class Alternate {
  /** Whether the program asked for the cursor keys. */
  private asked = false;
  /** The rows of the finger that are no whole turn of the wheel yet. */
  private rest = 0;

  constructor(private readonly terminal: Terminal) {
    const { parser } = terminal;
    // Each only looks on: xterm.js does what it does with the sequence.
    const sets = (asked: boolean) => (modes: (number | number[])[]) => {
      if (modes.includes(ALTERNATE_SCROLL)) {
        this.asked = asked;
      }
      return false;
    };
    parser.registerCsiHandler({ prefix: "?", final: "h" }, sets(true));
    parser.registerCsiHandler({ prefix: "?", final: "l" }, sets(false));
    terminal.attachCustomWheelEventHandler(() => this.leaves());
  }

  /** A new picture begins, in which no mode is set. */
  begins(): void {
    this.asked = false;
  }

  /**
   * Whether the wheel is left to xterm.js: it scrolls the normal screen,
   * reports to a program that has the mouse, and else types a cursor key.
   */
  leaves(): boolean {
    return this.asked || !this.alone;
  }

  /** A finger was put on the session. */
  touched(): void {
    this.rest = 0;
  }

  /**
   * A finger was drawn `rows` rows on, or back if negative. Returns how many
   * turns of the wheel that is, on or back, for a program that has the mouse.
   */
  drawn(rows: number): number {
    if (this.asked && this.alone) {
      this.arrows(rows);
    }
    return this.full && !this.alone ? this.turns(rows) : 0;
  }

  /** Types an arrow key for each of `rows` rows: down, or up if negative. */
  private arrows(rows: number): void {
    const key = this.terminal.modes.applicationCursorKeysMode ? "\x1bO" : "\x1b[";
    const [up, down] = [Math.max(-rows, 0), Math.max(rows, 0)];
    this.terminal.input(`${key}A`.repeat(up) + `${key}B`.repeat(down));
  }

  /** How many turns of the wheel `rows` more rows of the finger make. */
  private turns(rows: number): number {
    this.rest += rows;
    const turns = Math.trunc(this.rest / TURN);
    this.rest -= turns * TURN;
    return turns;
  }

  /** Whether the alternate screen is there. */
  private get full(): boolean {
    return this.terminal.buffer.active.type === "alternate";
  }

  /** Whether the alternate screen is there, and its program does not have the mouse. */
  private get alone(): boolean {
    return this.full && this.terminal.modes.mouseTrackingMode === "none";
  }
}
