// Draws the status strip of the phone layout, and has a swipe along it
// heard. What it says is decided in header.ts, and what is a swipe in
// swipe.ts.
import { edge } from "./colours";
import { type Entry, STRIP } from "./fit";
import type { Texts } from "./header";
import { Items } from "./items";
import type { Row } from "./messages";
import { Swipe } from "./swipe";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class Strip {
  private readonly items: Items;

  /** `goes` is told by how many sessions a swipe goes on. The strip shows `entries`, or its default items. */
  constructor(goes: (by: 1 | -1) => void, entries: Entry[] | null, signal: AbortSignal) {
    this.items = new Items(element("strip-items"), "strip-", entries ?? STRIP);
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

  /** Says `texts` of the selected session, which is that of `row` if it is listed. */
  draw(texts: Texts, row: Row | undefined): void {
    this.items.draw(texts, row);
    element("strip").style.setProperty("--edge", edge(row?.colour ?? null));
  }
}
