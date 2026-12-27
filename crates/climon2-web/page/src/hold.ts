// A key of the key row that a finger holds down (#2256). It repeats, as a
// keyboard's key does. A tap is no hold: its click presses the key as the
// finger lifts, and so a swipe that begins on a key presses nothing. A hold
// presses its key itself, and the click that ends it, which not every
// browser makes, presses nothing more.

/** How long a finger is on a key before the key is pressed for it, and how long after each press the next one is, in ms: Android's own numbers for a held key. */
export const WAIT = 400;
export const PACE = 50;

/** The keys that repeat, by their names in the preference `key_row`. */
const REPEATING = ["Left", "Down", "Up", "Right", "PageUp", "PageDown", "Delete"];

/** Whether the key `name` repeats while it is held. */
export function repeats(name: string): boolean {
  return REPEATING.includes(name);
}

export class Hold {
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** The key that the last finger held for long enough. */
  private held: string | undefined;
  /** Whether it is held still. */
  private under = false;

  /** `over` is called when a hold that pressed its key has ended. */
  constructor(private readonly over: () => void) {}

  /** A finger is on the key `name`, which `presses` presses, as a repeat or not. */
  begins(name: string, presses: (repeat: boolean) => void): void {
    this.ends();
    this.held = undefined;
    this.timer = setTimeout(() => {
      this.held = name;
      this.under = true;
      this.goesOn(presses);
      presses(false);
    }, WAIT);
  }

  /** The finger is on the key no more, or the key is not to be pressed for it any more. */
  ends(): void {
    clearTimeout(this.timer);
    if (this.under) {
      this.under = false;
      this.over();
    }
  }

  /** Whether a click on the key `name` only ends its hold. A click that no finger made is `counted` 0 times by the browser. */
  made(name: string, counted: number): boolean {
    return counted > 0 && this.held === name;
  }

  /** The next repeat is set before a press is made, for the press may end the hold. */
  private goesOn(presses: (repeat: boolean) => void): void {
    this.timer = setTimeout(() => {
      this.goesOn(presses);
      presses(true);
    }, PACE);
  }
}
