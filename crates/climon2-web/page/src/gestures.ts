// Has the browser zoom the page by fingers, or not (zoom.ts). One way alone
// does not hold everywhere: an iPhone zooms by two fingers whatever the
// viewport says, and heeds the viewport for a field that takes the keyboard.

const ALWAYS = "width=device-width, initial-scale=1";

export class Gestures {
  /** Whether the page may be zoomed. */
  private zooms = true;

  /** They are the web view's until `signal`. What comes in its place, such as the pairing page, may be zoomed always. */
  constructor(private readonly signal: AbortSignal) {
    const refuses = (event: Event) => {
      if (!this.zooms && event.cancelable) {
        event.preventDefault();
      }
    };
    // What WebKit alone tells of two fingers.
    for (const gesture of ["gesturestart", "gesturechange", "gestureend"]) {
      document.addEventListener(gesture, refuses, { signal, passive: false });
    }
    document.addEventListener(
      "touchmove",
      (event) => {
        if (event.touches.length > 1) {
          refuses(event);
        }
      },
      { signal, passive: false },
    );
  }

  /** The page may be zoomed from now on, if that is `asked`, or not. */
  allows(asked: boolean): void {
    const zooms = asked || this.signal.aborted;
    this.zooms = zooms;
    const { classList } = document.documentElement;
    if (classList.contains("no-zoom") !== zooms) {
      return;
    }
    classList.toggle("no-zoom", !zooms);
    const viewport = document.querySelector('meta[name="viewport"]') as HTMLMetaElement;
    viewport.content = zooms ? ALWAYS : `${ALWAYS}, maximum-scale=1, user-scalable=no`;
  }
}
