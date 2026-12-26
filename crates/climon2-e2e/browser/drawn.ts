// What the page draws of a session, read from the page: the text, the place
// and the computed style of what the browser shows, and never the buffer or
// the state of xterm.js. A test compares it with cells that it writes by
// hand.
import { type Page, expect } from "@playwright/test";
import type { Clocks } from "./harness";

/** A cell that shows something. What is not named is as in a blank cell. */
export interface Cell {
  /** Its column, counted from 0. */
  column: number;
  /** Its character, with the combining characters after it. */
  text: string;
  /** The colour of its text, unless it is the terminal's own. */
  colour?: string;
  /** The colour behind it, unless it is the terminal's own. */
  ground?: string;
  bold?: true;
  italic?: true;
  /** The kinds of line drawn on it, as the browser names them. */
  line?: string;
}

/** The cursor as it is drawn. */
export interface Cursor {
  row: number;
  column: number;
  shape: "block" | "bar" | "underline" | "outline";
  blinks: boolean;
}

export interface Drawn {
  columns: number;
  /** The cells of each row that show something, in order of their columns. */
  rows: Cell[][];
  cursor: Cursor | null;
}

/** The terminal's own colours of the text, which the cursor has too, and of the ground. */
export const TEXT = "rgb(255, 255, 255)";
export const GROUND = "rgb(20, 22, 27)";

/** The cells of `text`, one for each of its letters, from `column` on, that all look as `look` says. */
export function cells(column: number, text: string, look: Partial<Cell> = {}): Cell[] {
  const all = Array.from(text, (letter, at) => ({ column: column + at, text: letter, ...look }));
  return all.filter((cell) => cell.text !== " " || look.ground || look.line);
}

/** Reads what the terminal of `page` shows now. */
export function drawn(page: Page): Promise<Drawn> {
  return page.evaluate(
    ({ TEXT }) => {
      const CLEAR = "rgba(0, 0, 0, 0)";
      const rows = document.querySelector("#terminal .xterm-rows") as HTMLElement;
      const { fontSize, fontFamily } = getComputedStyle(rows);
      const pen = document.createElement("canvas").getContext("2d") as CanvasRenderingContext2D;
      pen.font = `${fontSize} ${fontFamily}`;
      // The picture has a whole number of columns, each about as wide as a letter.
      const wide = rows.children[0].getBoundingClientRect();
      const columns = Math.round(wide.width / pen.measureText("W").width);
      const columnOf = (left: number) => Math.round((left - wide.left) / (wide.width / columns));

      const characters = new Intl.Segmenter("en", { granularity: "grapheme" });
      let cursor: Cursor | null = null;
      const cellsOf = (part: HTMLElement, row: number): Cell[] => {
        const style = getComputedStyle(part);
        const look: Partial<Cell> = {};
        // A blink is read at its start, where it shows the cursor.
        const blinks = part.getAnimations();
        for (const blink of blinks) {
          blink.pause();
          blink.currentTime = 0;
        }
        const isCursor = part.classList.contains("xterm-cursor");
        if (isCursor) {
          const shape =
            style.outlineStyle !== "none"
              ? "outline"
              : style.boxShadow !== "none"
                ? "bar"
                : style.borderBottomStyle !== "none"
                  ? "underline"
                  : "block";
          const { left } = part.getBoundingClientRect();
          cursor = { row, column: columnOf(left), shape, blinks: blinks.length > 0 };
        }
        // A cursor that fills its cell has the cell's colours changed.
        const filled = isCursor && style.backgroundColor === TEXT;
        if (style.color !== TEXT && !filled) {
          look.colour = style.color;
        }
        if (style.backgroundColor !== CLEAR && !filled) {
          look.ground = style.backgroundColor;
        }
        if (Number(style.fontWeight) >= 700) {
          look.bold = true;
        }
        if (style.fontStyle === "italic") {
          look.italic = true;
        }
        if (style.textDecorationLine !== "none") {
          look.line = `${style.textDecorationLine} ${style.textDecorationStyle}`;
        }
        const node = part.firstChild;
        if (!(node instanceof Text)) {
          return [];
        }
        const cells: Cell[] = [];
        for (const { segment, index } of characters.segment(node.data)) {
          const range = document.createRange();
          range.setStart(node, index);
          range.setEnd(node, index + segment.length);
          const column = columnOf(range.getBoundingClientRect().left);
          const text = segment === "\u00a0" ? " " : segment;
          if (text !== " " || look.ground || look.line) {
            cells.push({ column, text, ...look });
          }
        }
        return cells;
      };
      const read = Array.from(rows.children, (row, at) =>
        Array.from(row.children, (part) => cellsOf(part as HTMLElement, at)).flat(),
      );
      return { columns, rows: read, cursor };
    },
    { TEXT },
  );
}

/**
 * How wide `page` draws a letter of the terminal's font at its size now, in
 * CSS pixels: 0.6 of the size, which a browser may round to a whole pixel.
 * It is measured on a text of the test's own.
 */
export function letter(page: Page): Promise<number> {
  return page.evaluate(() => {
    const rows = document.querySelector("#terminal .xterm-rows") as HTMLElement;
    const { fontSize, fontFamily } = getComputedStyle(rows);
    const text = document.createElement("span");
    text.textContent = "W".repeat(100);
    Object.assign(text.style, { position: "absolute", fontSize, fontFamily, fontKerning: "none" });
    document.body.append(text);
    const { width } = text.getBoundingClientRect();
    text.remove();
    return width / 100;
  });
}

/** The text of each row, with a blank for each cell that shows nothing. */
export function texts({ rows }: Drawn): string[] {
  return rows.map((row) =>
    row.reduce((text, cell) => text.padEnd(cell.column) + cell.text, "").trimEnd(),
  );
}

/** One frame of a screen, in ms: xterm.js reads and draws in turns and frames of the page's clock. */
export const FRAME = 20;

/**
 * Lets frames pass until `find` gives something, and returns that: what the
 * page draws comes from a session, in its own time.
 */
export async function drawing<T>(
  clocks: Clocks,
  what: string,
  find: () => Promise<T | undefined>,
): Promise<T> {
  let found: T | undefined;
  const look = async () => {
    await clocks.advance(FRAME);
    found = await find();
    return found !== undefined;
  };
  await expect.poll(look, { message: `waiting for ${what}`, intervals: [10, 50] }).toBe(true);
  return found as T;
}

/** Lets frames pass until the terminal of `page` shows `text` in one row, and returns what it shows. */
export function shows(page: Page, clocks: Clocks, text: string): Promise<Drawn> {
  return drawing(clocks, `the page to draw ${text}`, async () => {
    const now = await drawn(page);
    return texts(now).some((row) => row.includes(text)) ? now : undefined;
  });
}

/** Chooses the session whose row in the list shows `label`, by a click. */
export async function choose(page: Page, label: string): Promise<void> {
  await page.locator("#sessions button").filter({ hasText: label }).click();
}
