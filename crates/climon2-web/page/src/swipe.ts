// A swipe along the status strip: one finger that goes to the side, further
// than a tap may slip and clearly more across than up or down. It counts
// when the finger is lifted, and once.

/** How far across a finger goes at least, in CSS pixels. */
export const LEAST = 48;

/** How far from where it touched a finger may slip in a tap, in CSS pixels. */
export const SLIP = 15;

/** Fingers, each at its place on the page. */
type Fingers = ArrayLike<{ clientX: number; clientY: number }>;

/** A place on the page, by its edges. */
type Box = Pick<DOMRect, "left" | "right" | "top" | "bottom">;

/** Whether the last finger was lifted, alone, within `box`: `touches` are those still down. */
export function liftedOn(box: Box, { touches, changedTouches }: { touches: Fingers; changedTouches: Fingers }): boolean {
  const finger = changedTouches[0];
  if (!finger || touches.length + changedTouches.length > 1) {
    return false;
  }
  return within(box, finger);
}

function within(box: Box, { clientX: x, clientY: y }: Fingers[number]): boolean {
  return x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
}

export class Swipe {
  /** The one finger on the strip, and where it touched. */
  private from: { id: number; x: number; y: number } | undefined;

  /** `goes` is told 1 for the next session, by a swipe to the left, and -1 for the one before. */
  constructor(private readonly goes: (by: 1 | -1) => void) {}

  /** Finger `id` touched the strip. One that is not the `first` on the page makes it no swipe. */
  touches(id: number, x: number, y: number, first: boolean): void {
    this.from = first ? { id, x, y } : undefined;
  }

  /** Whether the finger, which is at this place now, may still be tapping. */
  slips(x: number, y: number): boolean {
    const { from } = this;
    return from !== undefined && Math.hypot(x - from.x, y - from.y) <= SLIP;
  }

  /** Finger `id` left the page at a place of its own. Whether that was a swipe. */
  lifts(id: number, x: number, y: number): boolean {
    const { from } = this;
    if (from?.id !== id) {
      return false;
    }
    this.from = undefined;
    const across = x - from.x;
    const least = Math.max(LEAST, 2 * Math.abs(y - from.y));
    if (Math.abs(across) < least) {
      return false;
    }
    this.goes(-Math.sign(across) as 1 | -1);
    return true;
  }

  /** The browser took the touch for something of its own. */
  cancels(): void {
    this.from = undefined;
  }
}
