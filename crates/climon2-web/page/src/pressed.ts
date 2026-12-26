// Keeps what is in a list where it is while the user presses something
// there. A browser sends no click for an element that was moved or taken out
// between the press and the release, and one that moves away under the
// pointer is not what the user lets go on: a click on a session's row did
// nothing when news about any session moved the rows just then (#2452), and
// one on a relay in the links dialog when news about any relay came (#2480).

/**
 * How long after the release a click may still come, in ms. With a mouse it
 * comes at once. With a finger it comes later: the browser may wait to see
 * whether the user taps twice.
 */
export const CLICKS = 500;

export class Pressed {
  private pressed = false;
  private waiting: (() => void) | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(host: Pick<HTMLElement, "addEventListener" | "ownerDocument">) {
    host.addEventListener("pointerdown", () => {
      clearTimeout(this.timer);
      this.pressed = true;
    });
    // The user may let go anywhere, and what was pressed hears of its click first.
    const { ownerDocument: page } = host;
    page.addEventListener("click", () => this.ends());
    page.addEventListener("pointercancel", () => this.ends());
    page.addEventListener("pointerup", () => {
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.ends(), CLICKS);
    });
  }

  /** Has `move` move what is in the list: now, or once the press is over, unless a later one takes its place. */
  moves(move: () => void): void {
    this.waiting = move;
    if (!this.pressed) {
      this.ends();
    }
  }

  /** The press is over, if there was one. */
  private ends(): void {
    this.pressed = false;
    const { waiting } = this;
    this.waiting = undefined;
    waiting?.();
  }
}

/** The press of each list. */
const presses = new WeakMap<HTMLElement, Pressed>();

/** The press in the list `host`: one for as long as the element is there, whichever view draws it. */
export function pressedIn(host: HTMLElement): Pressed {
  const pressed = presses.get(host) ?? new Pressed(host);
  presses.set(host, pressed);
  return pressed;
}
