// The wheel and the finger over the alternate screen, which has no history
// and never uncovers that of the normal screen. There they are the cursor
// keys, one a row, and only where the program asked for that ("alternate
// scroll", mode 1007), as in the TUI monitor. xterm.js makes them keys for
// every program, and does not know the mode.
import type { Terminal } from "@xterm/xterm";

const ALTERNATE_SCROLL = 1007;

export class Alternate {
  /** Whether the program asked for the cursor keys. */
  private asked = false;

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

  /**
   * A finger was drawn `rows` rows on, or back if negative. A program that
   * has the mouse is told nothing of it: a finger is no wheel.
   */
  drawn(rows: number): void {
    if (this.asked && this.alone) {
      const key = this.terminal.modes.applicationCursorKeysMode ? "\x1bO" : "\x1b[";
      const [up, down] = [Math.max(-rows, 0), Math.max(rows, 0)];
      this.terminal.input(`${key}A`.repeat(up) + `${key}B`.repeat(down));
    }
  }

  /** Whether the alternate screen is there, and its program does not have the mouse. */
  private get alone(): boolean {
    const { buffer, modes } = this.terminal;
    return buffer.active.type === "alternate" && modes.mouseTrackingMode === "none";
  }
}
