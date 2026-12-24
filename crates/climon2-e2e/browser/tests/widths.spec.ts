// The cells that the page puts each character in, against the monitor
// library's model of a terminal (#1340). The model is asked through the test
// tool `climon2-page-model`, and the page's are read from what it draws.
import { execFile } from "node:child_process";
import { drawn } from "../drawn";
import { expect, test } from "../harness";
import { draws, shown } from "../shown";
import { DIFFER } from "../widths";

/** `all` in parts of `size`. */
function parts<T>(all: T[], size: number): T[][] {
  const count = Math.ceil(all.length / size);
  return Array.from({ length: count }, (_, at) => all.slice(at * size, (at + 1) * size));
}

/** The columns of the bars in each row of the library's model, given `output`. */
function modelled(columns: number, rows: number, output: string): Promise<number[][]> {
  return new Promise((resolve, reject) => {
    const tool = process.env.CLIMON2_PAGE_MODEL as string;
    const options = { maxBuffer: 1 << 30 };
    const asked = execFile(tool, [`${columns}`, `${rows}`], options, (error, said) => {
      if (error) {
        reject(error);
        return;
      }
      const cells: [number, string][][] = JSON.parse(said);
      resolve(cells.map((row) => row.filter(([, text]) => text === "|").map(([at]) => at)));
    });
    asked.stdin?.end(output);
  });
}

test("WREQ-19: the page puts each character in the cells of the library's model, but those named", async ({ page, web, clocks, used }) => {
  await page.setViewportSize({ width: 2400, height: 1500 });
  const program = await shown(page, web, clocks, used);
  const { columns, rows } = await drawn(page);
  // Of each range that differs its ends and its middle, the characters
  // beside it, and all of the common blocks: a browser takes minutes to find
  // that it has no font for each of thousands.
  const named = new Map<number, [model: number, page: number]>();
  const table = new Set<number>();
  for (const [first, last, model, page] of DIFFER) {
    table.add(first - 1).add(last + 1);
    table.add(first).add(Math.floor((first + last) / 2)).add(last);
    for (let one = first; one <= last; one += 1) {
      named.set(one, [model, page]);
    }
  }
  for (const [first, last] of [
    [0x21, 0x7e],
    [0xa1, 0x17f],
    [0x300, 0x36f],
    [0x391, 0x3c9],
    [0x2010, 0x2027],
    [0x2190, 0x21ff],
    [0x2300, 0x23ff],
    [0x2500, 0x27bf],
    [0x3041, 0x3096],
    [0x4e00, 0x4e40],
    [0xac00, 0xac40],
    [0xe0a0, 0xe0d4],
    [0xff01, 0xffe6],
    [0x1f300, 0x1f64f],
    [0x1f680, 0x1f6ff],
    [0x1f900, 0x1f9ff],
  ]) {
    for (let one = first; one <= last; one += 1) {
      table.add(one);
    }
  }
  const characters = [...table].sort((one, other) => one - other);
  expect(characters.length).toBeGreaterThan(2_500);

  // Each has four columns of two rows: a letter and itself, and below them a
  // bar at the column where the cursor then was, which shows how many cells
  // it took. A browser may draw the character itself wider or narrower than
  // its cells, as its font has it, so no bar is on its row.
  const across = Math.floor(columns / 4);
  const down = Math.floor((rows.length - 1) / 2);
  const wrong: string[] = [];
  for (const part of parts(characters, across * down)) {
    const places = part.map((one, at) => ({
      one,
      row: 2 * Math.floor(at / across),
      column: (at % across) * 4,
    }));
    const output = places
      .map(({ one, row, column }) => {
        const itself = String.fromCodePoint(one);
        return `\x1b[${row + 1};${column + 1}Ho${itself}\x1b[B|`;
      })
      .join("");
    const model = await modelled(columns, rows.length, output);
    const now = await draws(page, clocks, program, output);
    const drawnBars = now.rows.map((row) =>
      row.filter(({ text }) => text === "|").map((bar) => bar.column),
    );
    for (const { one, row, column } of places) {
      const width = (all: number[]) =>
        all.filter((bar) => bar > column && bar < column + 4).map((bar) => bar - column - 1);
      const widths = [...width(model[row + 1]), ...width(drawnBars[row + 1])];
      const [first] = widths;
      const expected = named.get(one) ?? [first, first];
      if (JSON.stringify(widths) !== JSON.stringify(expected)) {
        wrong.push(`U+${one.toString(16)} is ${widths} wide and not ${expected}`);
      }
    }
  }
  expect(wrong).toEqual([]);
});
