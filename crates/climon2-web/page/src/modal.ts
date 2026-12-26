// What is true of every panel while it is open: it alone can be used, some
// keys are the panel's whatever it holds, and a key that is held down while
// one opens or closes does nothing more (WUI-08 and WACC-04 of the web
// monitor acceptance documents). Which panel is open is decided in panels.ts,
// and sheet.ts brings this to the document.
import { type Key, isTaken } from "./typing";

/** What a key asks of the panel on top. */
export type Asks = "close" | "next" | "previous";

const KEYS = new Map<string, Asks>([
  ["Escape", "close"],
  ["Tab", "next"],
  ["Shift+Tab", "previous"],
]);

/** What `press` asks of the panel on top, if it asks what every panel does. */
export function asks(press: Key): Asks | undefined {
  const { key, ctrlKey, altKey, metaKey, shiftKey } = press;
  if (isTaken(press) || [ctrlKey, altKey, metaKey].some(Boolean)) {
    return undefined;
  }
  return KEYS.get(shiftKey ? `Shift+${key}` : key);
}

/** Where an element is in the document. */
type Place<Other> = { compareDocumentPosition(other: Other): number };

/** What `compareDocumentPosition` says of one that comes later (DOM, `Node.DOCUMENT_POSITION_FOLLOWING`). */
const FOLLOWING = 4;

/**
 * Where Tab goes from `at` among `stops`, which are in the document's order,
 * or Shift+Tab, which goes `back`: round either end, so that the keyboard
 * stays among them.
 */
export function beyond<Stop extends Place<Stop>>(
  stops: readonly Stop[],
  at: Stop,
  back: boolean,
): Stop | undefined {
  const follows = (one: Stop, other: Stop) =>
    (one.compareDocumentPosition(other) & FOLLOWING) !== 0;
  return back
    ? (stops.findLast((stop) => follows(stop, at)) ?? stops.at(-1))
    : (stops.find((stop) => follows(at, stop)) ?? stops[0]);
}

/** A part of the view, as far as it is shown and can be used. */
type Part = { hidden: unknown; inert: boolean };

/**
 * Shows those of `dialogs` that are `open`, of which the last lies on top,
 * and leaves that one alone of `parts` to be used. With none open each part
 * can be used.
 */
export function layers(
  parts: Iterable<Part>,
  dialogs: Iterable<Part>,
  open: readonly Part[],
): void {
  for (const dialog of dialogs) {
    dialog.hidden = !open.includes(dialog);
  }
  const top = open.at(-1);
  for (const part of parts) {
    part.inert = top !== undefined && part !== top;
  }
}

/**
 * The key that is held down. A press is for the sheet that was on top when
 * it began, or for the page where none was. A keyboard repeats a key while
 * it is held, and what it repeats is for no other: the Escape that closes a
 * panel closes only that one, and does not reach the session.
 */
export class Held {
  /** The sheet that was on top when the key was pressed. */
  private on: unknown;

  /** Whether the press goes on, with the sheet `top` on top now. */
  goes({ repeat }: Pick<KeyboardEvent, "repeat">, top: unknown): boolean {
    if (!repeat) {
      this.on = top;
    }
    return this.on === top;
  }
}
