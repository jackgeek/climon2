// What the user does to read back in a session's history, and what the page
// shows of it over the session: that older history is not shown, and the way
// back to the newest output. The wheel is xterm.js's to hear, but for what
// alternate.ts says. A finger is heard here: xterm.js does not scroll by one.
import type { Emulator } from "./emulator";
import { Finger } from "./finger";
import type { Place } from "./reading";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class HistoryView {
  private readonly heard = new AbortController();

  /** `host` is where the terminal of `emulator` is, or will be, open. */
  constructor(
    private readonly host: HTMLElement,
    private readonly emulator: Emulator,
  ) {
    const { signal } = this.heard;
    element("live").addEventListener("click", () => emulator.reading.latest(), { signal });
    // The wheel turned over what lies on the session is meant for the session.
    element("history").addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        this.screen?.dispatchEvent(new WheelEvent(event.type, event));
      },
      { signal, passive: false },
    );
    this.hearsFinger(signal);
  }

  /** What the terminal draws its rows in, once it is open. */
  private get screen(): Element | null {
    return this.host.querySelector(".xterm-screen");
  }

  private hearsFinger(signal: AbortSignal): void {
    const { host } = this;
    const { reading, alternate, terminal } = this.emulator;
    // Each acts on its own screen.
    const finger = new Finger((rows) => {
      reading.by(rows);
      alternate.drawn(rows);
    });
    host.addEventListener(
      "pointerdown",
      ({ pointerType, pointerId, clientY, isPrimary }) => {
        if (pointerType === "touch") {
          finger.touches(pointerId, clientY, isPrimary);
        }
      },
      { signal },
    );
    host.addEventListener(
      "pointermove",
      ({ pointerType, pointerId, clientY }) => {
        const { screen } = this;
        if (pointerType === "touch" && screen) {
          const row = screen.getBoundingClientRect().height / terminal.rows;
          if (finger.moves(clientY, row)) {
            // The row under it may be drawn anew, and the finger may leave the session.
            host.setPointerCapture(pointerId);
          }
        }
      },
      { signal },
    );
    const lifts = ({ pointerId }: PointerEvent) => finger.lifts(pointerId);
    document.addEventListener("pointerup", lifts, { signal });
    document.addEventListener("pointercancel", lifts, { signal });
  }

  /** The user is at `place`. */
  shows({ back, older }: Place): void {
    const over = element("history");
    // What is about to go cannot keep the keyboard.
    if (!back && over.contains(document.activeElement)) {
      this.emulator.terminal.focus();
    }
    over.hidden = !back;
    element("older").hidden = !older;
  }

  /** Shows nothing, and hears nothing more. */
  close(): void {
    this.heard.abort();
    element("history").hidden = true;
  }
}
