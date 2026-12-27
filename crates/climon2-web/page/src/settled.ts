// When a movement has settled. The session is resized once, when a drag or
// a panel has settled, and not at each step on the way (user story 111 of
// spec #1300): a program draws its whole screen anew at every size.

/** How long nothing may change before a movement counts as over, in ms. */
export const REST = 150;

/**
 * Hands on a value that changes in steps once it has stopped changing. The
 * first value there is, is handed on at once: nothing came before it.
 */
export class Settled<T> {
  private first = true;
  private held = false;
  private over = false;
  private waiting: { value: T } | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly take: (value: T) => void) {}

  /** The value is `value` now. */
  changed(value: T): void {
    this.waiting = { value };
    if (this.first) {
      this.first = false;
      this.hand();
    } else {
      this.rest();
    }
  }

  /** The user holds what changes it, and may stop for as long as they like. */
  hold(): void {
    this.held = true;
    clearTimeout(this.timer);
  }

  /** The user let go. */
  release(): void {
    this.held = this.over;
    this.rest();
  }

  /** Nothing is handed on any more. */
  stop(): void {
    this.over = true;
    this.hold();
  }

  private rest(): void {
    clearTimeout(this.timer);
    if (!this.held) {
      this.timer = setTimeout(() => this.hand(), REST);
    }
  }

  private hand(): void {
    const { waiting } = this;
    this.waiting = undefined;
    if (waiting) {
      this.take(waiting.value);
    }
  }
}
