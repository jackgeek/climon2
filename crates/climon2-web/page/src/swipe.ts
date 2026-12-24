// A swipe along the status strip: one finger that goes to the side, further
// than a tap may slip and clearly more across than up or down. It counts
// when the finger is lifted, and once.

/** How far across a finger goes at least, in CSS pixels. */
export const LEAST = 48;

export class Swipe {
  /** The one finger on the strip, and where it touched. */
  private from: { id: number; x: number; y: number } | undefined;

  /** `goes` is told 1 for the next session, by a swipe to the left, and -1 for the one before. */
  constructor(private readonly goes: (by: 1 | -1) => void) {}

  /** Finger `id` touched the strip. One that is not the `first` on the page makes it no swipe. */
  touches(id: number, x: number, y: number, first: boolean): void {
    this.from = first ? { id, x, y } : undefined;
  }

  /** Finger `id` left the page at a place of its own. */
  lifts(id: number, x: number, y: number): void {
    const { from } = this;
    if (from?.id !== id) {
      return;
    }
    this.from = undefined;
    const across = x - from.x;
    const least = Math.max(LEAST, 2 * Math.abs(y - from.y));
    if (-across >= least) {
      this.goes(1);
    }
    if (across >= least) {
      this.goes(-1);
    }
  }

  /** The browser took the touch for something of its own. */
  cancels(): void {
    this.from = undefined;
  }
}
