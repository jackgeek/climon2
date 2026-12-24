// Where the user reads a session: at its newest output, or back in its
// history. xterm.js holds the place: output, and rows that fall off a full
// history, leave the same rows on the screen while there are any, and typing
// returns to the newest output. Here is what the page says of the place, and
// the two cases in which xterm.js alone would leave the user in the wrong one.
import type { Terminal } from "@xterm/xterm";

/** What the page says of where the user reads. */
export type Place = {
  /** Scrolled back from the newest output. */
  back: boolean;
  /**
   * At the oldest row there is, which was not the session's first. That is
   * the newest output too where there is no history to scroll back in.
   */
  older: boolean;
};

export class Reading {
  private told: Place = { back: false, older: false };
  /**
   * The user is back in the normal screen's history, and is to be at its
   * newest output as soon as there is any to go to.
   */
  private returns = false;
  /** The web monitor left older history out. */
  private omitted = false;
  /** The program cleared its history since: there is no older one any more. */
  private cleared = false;
  /** The user is being brought back to the rows they read, and is nowhere until then. */
  private moving = false;
  /** Nothing of the picture is drawn yet: history may still come. */
  private blank = true;

  /** `terminal` keeps `most` rows of history. `tell` is told each new place. */
  constructor(
    private readonly terminal: Terminal,
    private readonly most: number,
    private readonly tell: (place: Place) => void,
  ) {
    terminal.parser.registerCsiHandler({ final: "J" }, ([what]) => this.erases(what));
    terminal.onScroll(() => this.says());
    terminal.onWriteParsed(() => this.settles());
  }

  /** A new picture begins, and shows its newest output. */
  begins(): void {
    this.returns = false;
    this.cleared = false;
    this.blank = true;
  }

  /** Something of the picture was drawn. What came of its history came first. */
  draws(): void {
    this.blank = false;
    this.says();
  }

  /** The program cleared the history of the normal screen. */
  clears(): void {
    this.cleared = true;
  }

  /** Scrolls `rows` rows on, or back if negative. The alternate screen stays as it is. */
  by(rows: number): void {
    if (this.normal) {
      this.terminal.scrollLines(rows);
    }
  }

  /**
   * Does `change`, which gives the rows another height, and leaves the user
   * on the rows they read. xterm.js holds the place by its distance from the
   * first row, in pixels, and works it out anew only as it scrolls. So the
   * user goes to the newest row before, and by the first row back after.
   */
  keeps(change: () => void): void {
    const { viewportY } = this.terminal.buffer.active;
    this.moving = true;
    this.terminal.scrollToBottom();
    change();
    // Further than any distance that is left of the old height.
    this.terminal.scrollLines(-Number.MAX_SAFE_INTEGER);
    this.terminal.scrollToLine(viewportY);
    this.moving = false;
    this.says();
  }

  /** Shows the newest output again. */
  latest(): void {
    this.terminal.scrollToBottom();
  }

  /**
   * The user typed. xterm.js returns to the newest output on the screen that
   * is there. Under the alternate screen the normal one is to do so too.
   */
  typed(): void {
    if (!this.normal) {
      this.returns = this.behind;
    }
  }

  /** Whether the web monitor left older history out of what it sent. */
  omits(omitted: boolean): void {
    this.omitted = omitted;
    this.says();
  }

  private get normal(): boolean {
    return this.terminal.buffer.active.type === "normal";
  }

  /** Whether the normal screen shows rows before its newest. */
  private get behind(): boolean {
    const { viewportY, baseY } = this.terminal.buffer.normal;
    return viewportY < baseY;
  }

  /**
   * The program erases `what`. When that is the history (3) and the user is
   * back in it, xterm.js would leave the screen where it is from then on,
   * while output goes on below. It still does the erasing.
   */
  private erases(what: number | number[] | undefined): boolean {
    if (what === 3 && this.normal) {
      this.clears();
      this.returns = this.behind;
    }
    return false;
  }

  /** The terminal has read what it was given, so it can be scrolled. */
  private settles(): void {
    if (this.returns && this.normal && this.behind) {
      this.returns = false;
      this.latest();
    }
    // Not all that a program does to its history is told as a scroll.
    this.says();
  }

  /** Says where the user reads, when that changed. */
  private says(): void {
    const { back, older } = this.place;
    if (!this.moving && (back !== this.told.back || older !== this.told.older)) {
      this.told = { back, older };
      this.tell(this.told);
    }
  }

  private get place(): Place {
    const back = this.normal && this.behind && !this.returns;
    return { back, older: (back || this.drawn) && this.cut };
  }

  /**
   * Whether the normal screen shows and is drawn. Its oldest row is then in
   * sight at the newest output too, when there is no history before it.
   */
  private get drawn(): boolean {
    return this.normal && !this.blank;
  }

  /** Whether the oldest row is in sight and older ones were lost. A full history counts as one that lost some. */
  private get cut(): boolean {
    const { viewportY, baseY } = this.terminal.buffer.normal;
    return viewportY === 0 && ((this.omitted && !this.cleared) || baseY === this.most);
  }
}
