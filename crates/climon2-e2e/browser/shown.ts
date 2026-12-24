// A session that the page shows, whose program draws what a test gives it.
import { type Page, expect } from "@playwright/test";
import type { Used } from "./blanket";
import { type Cell, cells, choose, drawn, shows } from "./drawn";
import type { Clocks } from "./harness";
import { pair } from "./pairing";
import { Program } from "./program";
import type { WebMonitor } from "./web-monitor";

/** Clears the screen, with every colour and rendition as at the start. */
export const CLEAR = "\x1b[0m\x1b[2J\x1b[H";

/** The rows that show something, by their numbers from 0. */
export function filled(rows: Cell[][]): Record<number, Cell[]> {
  return Object.fromEntries(Object.entries(rows).filter(([, row]) => row.length > 0));
}

/** Pairs the browser of `page`, starts a program, and shows its session in the page. */
export async function shown(
  page: Page,
  web: WebMonitor,
  clocks: Clocks,
  used: Used,
): Promise<Program> {
  const program = await Program.start(web, "Fixture", used);
  await program.writes("ready");
  await pair(page, web, clocks, used);
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");
  return program;
}

/** How many times a program was asked to draw something. */
let marks = 0;

/** Has `program` write `output` on a clear screen, and returns what the page draws of it. */
export async function draws(page: Page, clocks: Clocks, program: Program, output: string) {
  // The last row says when all of it is drawn, and which of them it is. The
  // cursor is then where the program left it.
  const { rows } = await drawn(page);
  marks += 1;
  const mark = `=${marks}=`;
  await program.writes(`${CLEAR}${output}\x1b7\x1b[0m\x1b[${rows.length};1H${mark}\x1b8`);
  const now = await shows(page, clocks, mark);
  expect(now.rows.pop()).toEqual(cells(0, mark));
  return now;
}
