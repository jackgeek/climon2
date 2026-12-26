// Whether Snapshot mode is on, and what ends it (#1986; WTERM-10 of the web
// monitor acceptance documents, and "Snapshot mode" of text-selection.md,
// which the terminal monitor and the web view share). While it is on the page
// shows a picture of itself, whose text can be selected, and the session runs
// on beneath. snapshot-mode.ts puts the picture there and takes it away.
//
// A key for the session, a paste and another command end it, and then do what
// they do. So does all that has the page show another session or another
// size. An open palette does not, nor does a prefix that waits for its key.
import { MODIFIERS } from "./loss";
import type { Does } from "./router";
import type { Key } from "./typing";

/** The commands that leave the mode on: the palette, by which the others are run, and Copy selection. The toggle ends it by itself. */
const KEEPS = ["palette", "selection.copy", "session.snapshot"];

/** The panels that may lie over the picture: the palette, and the sheet of a phone that has it as a tab. */
const OVER = ["commands", "sessions"];

export class Frozen {
  /** What the page showed when the mode was turned on. */
  private about: string | undefined;

  /** Whether the mode is on. */
  get on(): boolean {
    return this.about !== undefined;
  }

  /** The mode is on from now on, of a page that shows what `about` says. */
  begins(about: readonly unknown[]): void {
    this.about = JSON.stringify(about);
  }

  /** Whether the page shows what it showed as the mode was turned on, by what `about` says now. */
  holds(about: readonly unknown[]): boolean {
    return this.about === JSON.stringify(about);
  }

  /** The mode is off. Whether it was on. */
  ends(): boolean {
    const { on } = this;
    this.about = undefined;
    return on;
  }
}

/** Whether the command `id` leaves the mode on when it runs. */
export function keeps(id: string): boolean {
  return KEEPS.includes(id);
}

/** Whether `panel` may be opened over the picture. */
export function covers(panel: string): boolean {
  return OVER.includes(panel);
}

/**
 * Whether `press`, which the keys of the page made `does` of, is a key for
 * the session and ends the mode. A modifier alone is none, nor is a key held
 * with the command key, which is the browser's. One that runs a command, or
 * tried to, is that command's, and one that is used up and types nothing is a
 * prefix.
 */
export function leaves({ key, metaKey }: Pick<Key, "key" | "metaKey">, { used, run, types }: Does): boolean {
  if (metaKey || MODIFIERS.includes(key) || run !== undefined) {
    return false;
  }
  return !used || types !== undefined;
}

/**
 * The text that `press` gives where a terminal leaves it to the browser to
 * type: a character with no Ctrl, or with Ctrl and Alt together, which is how
 * some browsers tell AltGr.
 */
export function gives({ key, ctrlKey, altKey }: Pick<Key, "key" | "ctrlKey" | "altKey">): string {
  return [...key].length === 1 && (!ctrlKey || altKey) ? key : "";
}
