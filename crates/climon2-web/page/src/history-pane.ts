// Where the page shows what was kept of a session (WSEL-08): the banner, and
// under it the terminal at the size that the history has, which may be more
// than there is room for. The user pans what does not fit. The room itself
// keeps its size, so that the web monitor hears of no other one.
//
// A session whose connection is lost is read in the same way (`reads`): no
// key of it is the terminal's, the keys that move the user in a history
// move them in it, and the browser's own keys, its copy among them, stay
// the browser's.
import type { Emulator } from "./emulator";
import type { Selection } from "./messages";
import { banner, moved } from "./retained";
import { plain } from "./supplied";

export class HistoryPane {
  private readonly heard = new AbortController();
  private readonly words = document.createElement("p");
  /** The columns and rows of the history that is shown, once it is drawn. */
  private grid = "";
  /** The rows of another history are drawn at another size, and so are those of this one in another font size. */
  private readonly sized = new ResizeObserver(() => this.redrawn());
  /** What is given each key that moves the user nowhere in a session that is only read, once it is. */
  private other: ((event: KeyboardEvent) => void) | undefined;

  /** `host` is where the terminal of `emulator` is, or will be, open. */
  constructor(
    private readonly host: HTMLElement,
    private readonly emulator: Emulator,
  ) {
    this.words.id = "banner";
    this.words.setAttribute("role", "status");
    host.prepend(this.words);
    // Before the terminal hears the key.
    host.addEventListener("keydown", (event) => this.pressed(event), {
      capture: true,
      signal: this.heard.signal,
    });
  }

  /** What pans, once the terminal is open. */
  private get pane(): HTMLElement | null {
    return this.host.querySelector(".xterm");
  }

  private get retained(): boolean {
    return this.host.classList.contains("retained");
  }

  /** The web monitor told `selection`. */
  told(selection: Selection): void {
    const says = banner(selection);
    const retained = says !== "";
    const begins = retained && !this.retained;
    plain(this.words, "in-place", says);
    this.host.classList.toggle("retained", retained);
    const screen = this.host.querySelector(".xterm-screen");
    if (begins && screen) {
      this.grid = "";
      // It says the size at once, and then each new one.
      this.sized.observe(screen);
    } else if (!retained) {
      this.sized.disconnect();
    }
  }

  /** What the terminal draws has another size. Another history shows its last rows. */
  private redrawn(): void {
    const { cols, rows } = this.emulator.terminal;
    const grid = `${cols} ${rows}`;
    if (grid !== this.grid) {
      this.grid = grid;
      this.newest();
    }
  }

  /**
   * Draws the text `pixels` large. Who is at the newest row stays there, and
   * who reads back keeps the row at the top and the column at the left.
   */
  sizes(pixels: number): void {
    const { emulator, pane } = this;
    if (!this.retained || !pane) {
      emulator.sizes(pixels);
      return;
    }
    const { viewportY, baseY } = emulator.terminal.buffer.active;
    const last = viewportY === baseY && pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 1;
    const before = this.cell();
    const [left, top] = [pane.scrollLeft / before.width, pane.scrollTop / before.height];
    emulator.sizes(pixels);
    const { width, height } = this.cell();
    pane.scrollTo({ left: left * width, top: last ? pane.scrollHeight : top * height });
  }

  /**
   * The session is only read from now on, though it may be no history: its
   * connection is lost. A key that moves the user nowhere in it is given to
   * `other`, and to nothing else of the page. With none it is as before.
   */
  reads(other: ((event: KeyboardEvent) => void) | undefined): void {
    this.other = other;
  }

  /** Shows the last rows of the picture. */
  newest(): void {
    const { pane } = this;
    pane?.scrollTo({ top: pane.scrollHeight });
  }

  /** The size of a cell on the page. */
  private cell(): { width: number; height: number } {
    const { cols, rows } = this.emulator.terminal;
    const drawn = this.host.querySelector(".xterm-screen")?.getBoundingClientRect();
    return { width: (drawn?.width ?? 0) / cols, height: (drawn?.height ?? 0) / rows };
  }

  /**
   * Moves the user by `rows` and `columns`: through the history first, and
   * by what it does not have through what the room does not show.
   */
  by(rows: number, columns: number): void {
    const { terminal, reading } = this.emulator;
    const before = terminal.buffer.active.viewportY;
    reading.by(rows);
    const left = rows - (terminal.buffer.active.viewportY - before);
    const { width, height } = this.cell();
    this.pane?.scrollBy({ left: columns * width, top: left * height });
  }

  /** No key in a history is the terminal's, nor in a session that is only read. */
  private pressed(event: KeyboardEvent): void {
    const { pane } = this;
    if (!(this.retained || this.other) || !pane || !pane.contains(event.target as Node)) {
      return;
    }
    event.stopImmediatePropagation();
    const page = Math.floor(pane.clientHeight / this.cell().height);
    const move = moved(event, { page, all: this.emulator.terminal.buffer.active.length });
    if (move) {
      event.preventDefault();
      this.by(move.rows, move.columns);
    } else if (!this.retained) {
      this.other?.(event);
    }
  }

  /** Leaves nothing on the page, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.sized.disconnect();
    this.host.classList.remove("retained");
    this.words.remove();
  }
}
