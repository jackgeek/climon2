// What was kept of a session that is not connected, or that ended (WSEL-08):
// what the page says over it, and which keys move the user in it. No key of
// it is for a program, so those that have a use in reading are the page's,
// and all others stay the browser's, its own copy among them.
import type { Selection } from "./messages";

/** The banner over the history of `selection`, in the web monitor's words. Empty where there is none. */
export function banner(selection: Selection | undefined): string {
  return selection?.view === "history" ? (selection.message ?? "") : "";
}

/** What the button to the newest row of `selection` says. Nothing of a history that was kept is live. */
export function latest({ view }: Selection): string {
  return view === "history" ? "↓ End" : "↓ Live";
}

/** How far the user moves: rows down and columns right, less than none for up and left. */
export type Move = { rows: number; columns: number };

/** How many columns one press of an arrow key pans. */
const PAN = 8;

/** The room there is to move in. */
export type Extent = {
  /** The rows that show at once. */
  page: number;
  /** All rows there are. */
  all: number;
};

/** How the key of `press` moves the user in a history of `extent`, if it does. */
export function moved(
  { key, ctrlKey, metaKey, altKey }: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">,
  { page, all }: Extent,
): Move | undefined {
  if (ctrlKey || metaKey || altKey) {
    return undefined;
  }
  // One row of the page before stays in sight.
  const most = Math.max(page - 1, 1);
  const moves = new Map<string, Move>([
    ["ArrowUp", { rows: -1, columns: 0 }],
    ["ArrowDown", { rows: 1, columns: 0 }],
    ["ArrowLeft", { rows: 0, columns: -PAN }],
    ["ArrowRight", { rows: 0, columns: PAN }],
    ["PageUp", { rows: -most, columns: 0 }],
    ["PageDown", { rows: most, columns: 0 }],
    ["Home", { rows: -all, columns: 0 }],
    ["End", { rows: all, columns: 0 }],
  ]);
  return moves.get(key);
}
