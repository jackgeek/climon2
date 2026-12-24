// Draws the status strip of the phone layout, and has a swipe along it
// heard. What it says is decided in header.ts, and what is a swipe in
// swipe.ts.
import { edge } from "./colours";
import type { strip } from "./header";
import type { Row } from "./messages";
import { Swipe } from "./swipe";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class Strip {
  /** `goes` is told by how many sessions a swipe goes on. */
  constructor(goes: (by: 1 | -1) => void, signal: AbortSignal) {
    const swipe = new Swipe(goes);
    const host = element("strip");
    host.addEventListener(
      "pointerdown",
      ({ pointerId, clientX, clientY, isPrimary }) => swipe.touches(pointerId, clientX, clientY, isPrimary),
      { signal },
    );
    // Chromium takes a quick swipe for the start of a scroll of its own, and
    // then no tap that follows within a second or so for a click. The page
    // takes the finger's way itself. Two fingers are the browser's.
    host.addEventListener(
      "touchmove",
      (event) => {
        if (event.touches.length === 1 && event.cancelable) {
          event.preventDefault();
        }
      },
      { signal, passive: false },
    );
    // It may be lifted anywhere.
    document.addEventListener(
      "pointerup",
      ({ pointerId, clientX, clientY }) => swipe.lifts(pointerId, clientX, clientY),
      { signal },
    );
    document.addEventListener("pointercancel", () => swipe.cancels(), { signal });
  }

  /** Says `items` of the selected session, which is that of `row` if it is listed. */
  draw(items: ReturnType<typeof strip>, row: Row | undefined): void {
    for (const [item, text] of Object.entries(items)) {
      element(`strip-${item}`).textContent = text;
    }
    element("strip").style.setProperty("--edge", edge(row?.colour ?? null));
  }
}
