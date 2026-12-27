// What the user does to read back in a session's history, and what the page
// shows of it over the session: that older history is not shown, and the way
// back to the newest output. The first is shown at the oldest row, which the
// newest output is too when none of the history came. The wheel is xterm.js's to hear, but for what
// alternate.ts says. A finger is heard here: xterm.js does not scroll by one.
import type { Emulator } from "./emulator";
import { Finger } from "./finger";
import type { HistoryPane } from "./history-pane";
import type { Selection } from "./messages";
import type { Place } from "./reading";
import { latest } from "./retained";

/** An element `name` with the ID `id`, by which the stylesheet knows it, and `content`. */
function made(name: string, id: string, ...content: (string | Node)[]): HTMLElement {
  const element = document.createElement(name);
  element.id = id;
  element.append(...content);
  return element;
}

export class HistoryView {
  private readonly heard = new AbortController();
  private readonly older = made("span", "older", "Older history is not shown");
  private readonly live = made("button", "live");
  /** What lies over the session while there is one of them to show. */
  private readonly over = made("div", "history", this.older, this.live);

  /** `host` is where the terminal of `emulator` is, or will be, open, and `pane` moves the user in it. */
  constructor(
    private readonly host: HTMLElement,
    private readonly emulator: Emulator,
    private readonly pane: HistoryPane,
  ) {
    const { signal } = this.heard;
    this.live.setAttribute("type", "button");
    this.over.hidden = true;
    // Before the terminal, which keeps the Tab key to itself.
    host.prepend(this.over);
    const newest = () => {
      emulator.reading.latest();
      // Of a history that is larger than the room, its last rows may be out of sight still.
      pane.newest();
    };
    this.live.addEventListener("click", newest, { signal });
    // The wheel turned over what lies on the session is meant for the session.
    this.over.addEventListener(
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
    const { host, pane } = this;
    const { alternate, terminal } = this.emulator;
    // Each acts on its own screen.
    let at = { clientX: 0, clientY: 0 };
    const finger = new Finger((rows) => {
      pane.by(rows, 0);
      const turns = alternate.drawn(rows);
      for (let turn = 0; turn < Math.abs(turns); turn += 1) {
        // xterm.js reports the wheel as the program asked for it.
        const { DOM_DELTA_LINE } = WheelEvent;
        this.screen?.dispatchEvent(
          new WheelEvent("wheel", { ...at, deltaY: Math.sign(turns), deltaMode: DOM_DELTA_LINE, bubbles: true, cancelable: true }),
        );
      }
    });
    host.addEventListener(
      "pointerdown",
      ({ pointerType, pointerId, clientY, isPrimary }) => {
        if (pointerType === "touch") {
          alternate.touched();
          finger.touches(pointerId, clientY, isPrimary);
        }
      },
      { signal },
    );
    host.addEventListener(
      "pointermove",
      ({ pointerType, pointerId, clientX, clientY }) => {
        const { screen } = this;
        if (pointerType === "touch" && screen) {
          at = { clientX, clientY };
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

  /** The web monitor told `selection`. */
  told(selection: Selection): void {
    this.live.textContent = latest(selection);
  }

  /** The user is at `place`. */
  shows({ back, older }: Place): void {
    const { over } = this;
    // What is about to go cannot keep the keyboard.
    if (!back && over.contains(document.activeElement)) {
      this.emulator.terminal.focus();
    }
    over.hidden = !(back || older);
    this.live.hidden = !back;
    this.older.hidden = !older;
  }

  /** Leaves nothing on the page, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.over.remove();
  }
}
