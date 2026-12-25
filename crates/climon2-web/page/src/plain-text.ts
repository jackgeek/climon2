// The text of a snapshot as the user copies it (resolutions #1137 and
// #1139, item LK37; WTERM-08): lines, or the cells of a rectangle.
import { Unicode11Addon } from "@xterm/addon-unicode11";
import type { IUnicodeVersionProvider, Terminal } from "@xterm/xterm";
import type { TextRow } from "./messages";

/** The lines, blocks and shapes that programs draw their frames with, as climon 1 had them. */
const DECORATIONS = /[\u2500-\u25ff]/g;

/** `text` with a blank for each decoration. */
const blanked = (text: string) => text.replace(DECORATIONS, " ");

/** The text of `rows`: those that a program wrote as one line are one. With `strip`, without decorations. */
export function lines(rows: readonly TextRow[], strip: boolean): string {
  const text = rows.map(({ text, wrapped }) => (wrapped ? text : `${text}\n`)).join("").replace(/\n$/, "");
  const stripped = () => text.split("\n").map((line) => blanked(line).trimEnd());
  return strip ? stripped().join("\n") : text;
}

/** The text of each of `rows` by itself, whose cells stay in their columns. With `strip`, without decorations. */
export function texts(rows: readonly TextRow[], strip: boolean): string[] {
  return rows.map(({ text }) => (strip ? blanked(text) : text));
}

/** The table of widths that the page draws the session with (emulator.ts), which its addon hands to a terminal. */
let widths = undefined as unknown as IUnicodeVersionProvider;
new Unicode11Addon().activate({
  unicode: {
    register(provider: IUnicodeVersionProvider) {
      widths = provider;
    },
  },
} as unknown as Terminal);

/**
 * The cells of a row that holds `text`: each character with its marks in the
 * first of its cells, and nothing in the second cell of a wide one.
 */
export function cells(text: string): string[] {
  const all: string[] = [];
  /** The cell of the last character. */
  let at = 0;
  for (const one of text) {
    const width = widths.wcwidth(one.codePointAt(0) as number);
    if (width === 0 && all.length > 0) {
      all[at] += one;
    } else {
      at = all.length;
      all.push(one, ...(width === 2 ? [""] : []));
    }
  }
  return all;
}

/** A cell of a snapshot. */
export type Cell = { row: number; column: number };

/** The cells from one corner to the opposite one, both of them within. */
export type Box = { top: number; bottom: number; left: number; right: number };

/**
 * The text in `box` of `rows`, without the blanks at the end of each row.
 * A wide character is copied when its first half is within. Where only its
 * second half is, a blank keeps the others in their columns.
 */
export function boxed(rows: readonly string[], { top, bottom, left, right }: Box): string {
  const row = (text: string) => {
    const [first, ...others] = cells(text).slice(left, right + 1);
    return [first || " ", ...others].join("").trimEnd();
  };
  return rows.slice(top, bottom + 1).map(row).join("\n");
}
