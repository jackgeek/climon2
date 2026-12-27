// Draws the status strip of the phone layout, and has a swipe along it and a
// tap on its label heard. What it says is decided in header.ts, and what is a swipe in
// swipe.ts.
import { edge } from "./colours";
import { type Entry, STRIP } from "./fit";
import type { Texts } from "./header";
import { type Beside, Items } from "./items";
import { Swipe } from "./swipe";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class Strip {
  private readonly items: Items;

  /** `goes` is told by how many sessions a swipe goes on, and `taps` of a tap on the label, which opens the sessions list. The strip shows `entries`, or its default items. */
  constructor(goes: (by: 1 | -1) => void, taps: () => void, entries: Entry[] | null, signal: AbortSignal) {
    this.items = new Items(element("strip-items"), "strip-", entries ?? STRIP);
    const swipe = new Swipe(goes);
    let swiped = false;
    const host = element("strip");
    host.addEventListener(
      "pointerdown",
      ({ pointerId, clientX, clientY, isPrimary }) => swipe.touches(pointerId, clientX, clientY, isPrimary),
      { signal },
    );
    // Chromium takes a quick swipe for the start of a scroll of its own, and
    // then no tap that follows within a second or so for a click. The page
    // takes the finger's way itself. Two fingers are the browser's. So is one
    // that only slips: an iPhone takes no tap for a click once the page took
    // any of its way, and a button of the strip did nothing then (#2582).
    host.addEventListener(
      "touchmove",
      (event) => {
        const [finger, second] = event.touches;
        if (finger && !second && event.cancelable && !swipe.slips(finger.clientX, finger.clientY)) {
          event.preventDefault();
        }
      },
      { signal, passive: false },
    );
    // It may be lifted anywhere.
    document.addEventListener(
      "pointerup",
      ({ pointerId, clientX, clientY }) => {
        swiped = swipe.lifts(pointerId, clientX, clientY);
      },
      { signal },
    );
    // A mouse that is dragged along the label clicks it too as it is let go.
    host.addEventListener(
      "click",
      ({ target }) => {
        if (!swiped && (target as Element).closest("#strip-label")) {
          taps();
        }
      },
      { signal },
    );
    document.addEventListener("pointercancel", () => swipe.cancels(), { signal });
  }

  /** Says `texts` of the selected session, and what else `beside` has of it. */
  draw(texts: Texts, beside: Beside): void {
    this.items.draw(texts, beside);
    element("strip").style.setProperty("--edge", edge(beside.row?.colour ?? null));
  }
}
