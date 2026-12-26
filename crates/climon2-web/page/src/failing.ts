// When the page counts as one that cannot draw (WSEL-10; resolution #1137,
// "This tab cannot render"): an error that its script did not catch while it
// draws a web view. The terminal draws in timers and frames of its own, and
// the rest of the view as messages come, so such an error comes to the page
// from the browser alone. What the page shows afterwards may be wrong or
// half drawn, and stays so: the page stops, says it, and does not load
// itself again (main.ts).
//
// The terminal is drawn as elements of the document. The page uses no
// graphics context, so it has none to lose.

export class Failing {
  private drawing = false;
  private failed = false;

  /** `script` is the address of the page's script, and `fails` is called once, when the page cannot draw. */
  constructor(
    private readonly script: string,
    private readonly fails: () => void,
  ) {}

  /** The page is `drawing` a web view from now on, or draws none. */
  draws(drawing: boolean): void {
    this.drawing = drawing;
  }

  /**
   * The browser tells of an error that nothing caught. One with no error in
   * it is a notice of the browser's own, and one of another script, such as
   * a browser extension's, says nothing of the page.
   */
  seen({ filename, error }: Pick<ErrorEvent, "filename" | "error">): void {
    if (this.drawing && !this.failed && filename === this.script && error) {
      this.failed = true;
      this.fails();
    }
  }
}
