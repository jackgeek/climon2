// What had the keyboard when a panel opened, and has it again when the panel
// closes, if it is still there.

/** What the page asks of an element that had the keyboard. */
type Focused = {
  matches(selector: string): boolean;
  getClientRects(): { length: number };
  focus(options: FocusOptions): void;
};

/** What cannot have the keyboard again: the page itself, where nothing had it, and a disabled control. */
const NEVER = "body, :disabled";
/** What takes text, and so would bring up the on-screen keyboard of a touch device. */
const FIELDS = "input, textarea";

export class Spot {
  constructor(private readonly at: Focused) {}

  /** Whether it can have the keyboard now, on a `touch` device or not. */
  there(touch: boolean): boolean {
    const { at } = this;
    return at.getClientRects().length > 0 && !at.matches(touch ? `${NEVER}, ${FIELDS}` : NEVER);
  }

  /** Gives it the keyboard. */
  focus(): void {
    this.at.focus({ preventScroll: true });
  }
}
