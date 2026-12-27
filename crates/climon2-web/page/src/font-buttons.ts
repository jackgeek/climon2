// The buttons that change the size of the session's text, in the toolbar and
// in the key row. The sizes are layout.ts's.
import type { Layout } from "./layout";

const element = (id: string) => document.getElementById(id) as HTMLElement;

const BUTTONS = [
  { ids: ["smaller-font", "key-smaller-font"], by: -1 },
  { ids: ["larger-font", "key-larger-font"], by: 1 },
].flatMap(({ ids, by }) => ids.map((id) => ({ id, by })));

/** Has each button `enlarges` the text by its step, which may be negative. */
export function hearsFonts(enlarges: (by: number) => void, signal: AbortSignal): void {
  for (const { id, by } of BUTTONS) {
    element(id).addEventListener("click", () => enlarges(by), { signal });
  }
}

/** Shows which of the buttons can do something in `layout`. */
export function drawFonts(layout: Layout): void {
  for (const { id, by } of BUTTONS) {
    // One that was disabled would lose the keyboard as it is pressed.
    element(id).setAttribute("aria-disabled", `${!layout.enlarges(by)}`);
  }
}
