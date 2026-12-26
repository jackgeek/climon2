// Draws the links slot of the header (relays.ts decides what it shows): one
// mark for this machine and one for each relay, and the name of the machine
// that the selected session comes from.
//
// A relay's name is text that a relay's user chose: it is only ever set as
// the text of an element, and it is a chip, as a machine is wherever it shows.
// This machine is no relay and has no chip, whatever a relay is called. A
// mark whose link is down is red and has another outline, so that it is not
// told by its colour alone.
//
// Every name is in the slot at once, one over the other, and only that of
// the filled mark is seen. So the slot is as wide for one session as for
// another, and choosing a session never folds the header.
import type { Mark, Slot } from "./relays";
import { labelled, plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The marks that each slot shows, as they were drawn. */
const shown = new WeakMap<HTMLElement, string>();

/** What this machine is called in the slot. */
const LOCAL = "local";

function mark({ source, down }: Mark): HTMLElement {
  const drawn = document.createElement("span");
  drawn.className = "mark";
  drawn.dataset.source = `${source}`;
  drawn.dataset.down = `${down}`;
  return drawn;
}

function named({ name, source }: Mark): HTMLElement {
  // Each name keeps its writing direction to itself, and is cut at its end.
  const drawn = document.createElement("bdi");
  drawn.className = name === null ? "local" : "machine";
  drawn.dataset.source = `${source}`;
  plain(drawn, "links-slot", name ?? LOCAL);
  return drawn;
}

/** Makes the slot show `slot`, or nothing where there is none or the header is to have no slot (`wanted`). */
export function draw(slot: Slot | null, wanted: boolean): void {
  const host = element("links");
  host.hidden = !wanted || slot === null;
  // Nobody is told of the marks one by one: the slot says them in words.
  labelled(host, "links-slot-said", slot?.says ?? "", "aria-label");
  element("links-notice").hidden = !slot?.notice;
  const marks = slot?.marks ?? [];
  const now = JSON.stringify(marks);
  if (now === (shown.get(host) ?? "[]")) {
    // Nothing of the marks is made again while they are the same.
    return;
  }
  shown.set(host, now);
  element("links-marks").replaceChildren(...marks.map(mark));
  element("links-names").replaceChildren(...marks.map(named));
}
