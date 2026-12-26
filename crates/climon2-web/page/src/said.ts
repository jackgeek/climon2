// What the page tells the user of what they just did, such as a paste that
// was not sent, in the web view where they did it and in no other: one line
// over the bottom of the session. It waits for nothing. A toast (toasts.ts) has
// a queue, which is the web monitor's, and a place of its own. While the line
// is shown it lies over the session (viewing.ts).

import { plain } from "./supplied";

/** How long it is shown, in ms. */
export const SHOWN = 3000;

export class Said {
  private timer: ReturnType<typeof setTimeout> | undefined;

  /**
   * What is told stands in `line`, which is not seen while it is empty.
   * `changed` is called when it comes to be seen, and when its time is over.
   */
  constructor(
    private readonly line: Pick<HTMLElement, "textContent" | "setAttribute">,
    private readonly changed: () => void,
  ) {}

  /** Whether something is told now. */
  get shown(): boolean {
    return this.line.textContent !== "";
  }

  /** Tells `text`, in place of what was told before it. */
  say(text: string): void {
    clearTimeout(this.timer);
    plain(this.line, "said", text);
    this.timer = setTimeout(() => {
      this.clear();
      this.changed();
    }, SHOWN);
    this.changed();
  }

  /** Tells none of `texts` any more: they are true no longer. Another line stays. */
  unsay(texts: string[]): void {
    if (texts.includes(String(this.line.textContent))) {
      this.clear();
      this.changed();
    }
  }

  /** Tells nothing any more. */
  clear(): void {
    clearTimeout(this.timer);
    this.line.textContent = "";
  }
}
