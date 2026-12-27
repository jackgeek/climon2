// Draws what stands in the place of the session where the page shows none:
// the take control screen (take.ts), that a session is too large
// (too-large.ts), or what there is to say with nothing to draw (vacant.ts).
import type { Screen } from "./take";
import { tooLarge } from "./too-large";
import { type Known, vacant } from "./vacant";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Shows `says` in the part `id` of the page, which is not there without it. */
function says(id: string, says: string | undefined): void {
  element(id).hidden = says === undefined;
  plain(element(`${id}-says`), "in-place", says);
}

/** Draws it for what the web monitor `told`, with the take control `screen` if that is shown. */
export function draw(told: Known & { lost: boolean }, screen: Screen | undefined): void {
  says("take-control", screen?.says);
  (element("take-control-button") as HTMLButtonElement).disabled = !screen?.armed || told.lost;
  says("too-large", tooLarge(told.selection)?.says);
  const nothing = vacant(told).join("\n");
  element("vacant").hidden = nothing === "";
  element("vacant").classList.toggle("small", told.small);
  // Written anew, the same words would be read out again.
  if (element("vacant-says").textContent !== nothing) {
    plain(element("vacant-says"), "in-place", nothing);
  }
}
