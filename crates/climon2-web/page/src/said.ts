// What the page tells the user of what they just did, such as a paste that
// was not sent: one line over the bottom of the session, for as long as a
// toast stays. The toasts of the web view, once there are any, take its
// place.

/** How long it is shown, in ms. */
export const SHOWN = 3000;

export class Said {
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** What is told stands in `line`, which is not seen while it is empty. */
  constructor(private readonly line: Pick<HTMLElement, "textContent">) {}

  /** Tells `text`, in place of what was told before it. */
  say(text: string): void {
    clearTimeout(this.timer);
    this.line.textContent = text;
    this.timer = setTimeout(() => this.clear(), SHOWN);
  }

  /** Tells nothing any more. */
  clear(): void {
    clearTimeout(this.timer);
    this.line.textContent = "";
  }
}
