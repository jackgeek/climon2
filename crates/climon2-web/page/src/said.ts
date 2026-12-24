// What the page tells the user of what they just did, such as a paste that
// was not sent: one line over the bottom of the session, for as long as a
// toast stays. The toasts of the web view, once there are any, take its
// place. While it is shown it lies over the session (viewing.ts).

/** How long it is shown, in ms. */
export const SHOWN = 3000;

export class Said {
  private timer: ReturnType<typeof setTimeout> | undefined;

  /**
   * What is told stands in `line`, which is not seen while it is empty.
   * `changed` is called when it comes to be seen, and when its time is over.
   */
  constructor(
    private readonly line: Pick<HTMLElement, "textContent">,
    private readonly changed: () => void,
  ) {}

  /** Whether something is told now. */
  get shown(): boolean {
    return this.line.textContent !== "";
  }

  /** Tells `text`, in place of what was told before it. */
  say(text: string): void {
    clearTimeout(this.timer);
    this.line.textContent = text;
    this.timer = setTimeout(() => {
      this.clear();
      this.changed();
    }, SHOWN);
    this.changed();
  }

  /** Tells nothing any more. */
  clear(): void {
    clearTimeout(this.timer);
    this.line.textContent = "";
  }
}
