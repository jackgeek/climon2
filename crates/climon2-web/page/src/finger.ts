// One finger that is drawn over the session scrolls it: the rows go with the
// finger, a whole row at a time, and stop when it does. Two fingers are the
// browser's, and scroll nothing.

export class Finger {
  /** The fingers on the session, by the numbers the browser gives them. */
  private readonly down = new Set<number>();
  /** How far down the page the finger was when the rows were last where it is. */
  private at: number | undefined;

  /** `draws` is told how many rows on the finger scrolled, which is less than none for back. */
  constructor(private readonly draws: (rows: number) => void) {}

  /**
   * Finger `id` touched the session `y` pixels down the page. The `first`
   * is on the page alone, so no other is there any more.
   */
  touches(id: number, y: number, first: boolean): void {
    if (first) {
      this.down.clear();
    }
    this.down.add(id);
    this.at = y;
  }

  /** Finger `id` is gone. One that stays goes on from where it is next. */
  lifts(id: number): void {
    this.down.delete(id);
    this.at = undefined;
  }

  /** A finger moved to `y`, over rows that are `row` pixels high. Whether that scrolled. */
  moves(y: number, row: number): boolean {
    if (this.down.size !== 1) {
      return false;
    }
    this.at ??= y;
    const rows = Math.trunc((y - this.at) / row);
    if (rows === 0) {
      return false;
    }
    this.at += rows * row;
    this.draws(-rows);
    return true;
  }
}
