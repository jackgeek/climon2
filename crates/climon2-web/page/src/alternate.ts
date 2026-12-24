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
    const { buffer, modes } = this.terminal;
    return this.asked || buffer.active.type === "normal" || modes.mouseTrackingMode !== "none";
  }

  /**
   * A finger was drawn `rows` rows on, or back if negative. A program that
   * has the mouse is told nothing of it: a finger is no wheel.
   */
  drawn(rows: number): void {
    const { buffer, modes } = this.terminal;
    if (this.asked && buffer.active.type === "alternate" && modes.mouseTrackingMode === "none") {
      const key = `\x1b${modes.applicationCursorKeysMode ? "O" : "["}${rows < 0 ? "A" : "B"}`;
      this.terminal.input(key.repeat(Math.abs(rows)));
    }
  }
}
