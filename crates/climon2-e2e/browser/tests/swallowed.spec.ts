// WTERM-02 at the Page layer, for what is not a question (#1378): the page
// is the second layer behind the web monitor, which sends a browser text
// and cell control and nothing else. Given the rest all the same (given.ts),
// the page draws the text around it and does no more: nothing opens, nothing
// is copied, no title changes and nothing goes out as input. Questions are
// in replies.spec.ts.
import type { Page } from "@playwright/test";
import { type Cell, cells, drawn, shows } from "../drawn";
import { COLUMNS, ROWS, given, input } from "../given";
import { expect, test } from "../harness";

declare global {
  /** What the page asked of its browser that draws no cell: a window, the clipboard, a notification. */
  var asked: string[];
}

/** How a string starts, as an escape and in its one-byte form, and how it ends. */
const COMMAND = ["\x1b]", "\u009d"];
const DEVICE = ["\x1bP", "\u0090"];
const OTHER = ["\x1b_", "\u009f", "\x1b^", "\u009e", "\x1bX", "\u0098"];
const ENDS = ["\x1b\\", "\u009c"];

/** `content` as a string of each of `starts`, with each end. A bell ends a command too. */
function strings(starts: string[], ...content: string[]): string {
  const ends = starts === COMMAND ? [...ENDS, "\x07"] : ENDS;
  return content
    .flatMap((one) => starts.flatMap((start) => ends.map((end) => `${start}${one}${end}`)))
    .join("");
}

/** Control sequences, each as an escape and in its one-byte form. */
function controls(...sequences: string[]): string {
  return sequences.map((one) => `\x1b[${one}\u009b${one}`).join("");
}

const ADDRESS = "https://link.invalid/";
/** What a program writes, a row for each kind of thing, and each row's text when only that is drawn. */
const WRITTEN = [
  [strings(COMMAND, "0;TITLED", "1;TITLED", "2;TITLED") + controls("22t", "23t"), "titles"],
  // A link around text, and an address written as text.
  [`${strings(COMMAND, `8;;${ADDRESS}`)}LINKED${strings(COMMAND, "8;;")} ${ADDRESS}plain `, ""],
  [strings(COMMAND, "52;c;Q0xJUC1PVVQ=", "52;p;Q0xJUC1PVVQ="), "clipboard"],
  [
    strings(DEVICE, "q#0;2;0;0;0#0~~@@vv@@~~$") +
      strings(COMMAND, "1337;File=inline=1:SU1BR0UtT1VU") +
      strings(OTHER, "Gf=24,s=1,v=1;AAAA"),
    "images",
  ],
  // To an icon and back, a place, a size in pixels and in cells, the whole
  // screen, and 132 columns.
  [controls("2t", "1t", "3;10;10t", "4;200;300t", "8;20;100t", "9;1t", "10;1t", "?3h"), "window"],
  // A folder, a notice, a font, a mark of the shell's, and strings of no known kind.
  [
    strings(COMMAND, "7;file:///tmp", "9;NOTICE", "777;notify;NOTICE;NOTICE", "50;FONT", "133;A") +
      strings(DEVICE, "+q544e", "TEXT") +
      strings(OTHER, "TEXT"),
    "strings",
  ],
] as const;
const LINK_ROW = 1;

/** The middle of the cell at `row` and `column`, where the pointer goes. */
async function place(page: Page, row: number, column: number) {
  const box = await page.locator("#terminal .xterm-rows > div").nth(row).boundingBox();
  if (!box) {
    throw new Error(`row ${row} is not drawn`);
  }
  return { x: box.x + (box.width / COLUMNS) * (column + 0.5), y: box.y + box.height / 2 };
}

test("given what the web monitor strips, the page draws its text and does nothing else @all", async ({
  page,
  web,
  clocks,
  context,
}) => {
  const dialogs: string[] = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  const opened: string[] = [];
  context.on("page", (other) => opened.push(other.url()));

  const output = WRITTEN.map(([sequences, text]) => `${sequences}${text}\r\n`).join("");
  await given(page, web, `${output}END`);
  const address = page.url();
  const title = await page.title();
  await page.evaluate(() => {
    globalThis.asked = [];
    const asks = (what: string) => () => {
      asked.push(what);
      return null as never;
    };
    globalThis.open = asks("a window");
    navigator.clipboard.writeText = asks("the clipboard");
    navigator.clipboard.write = asks("the clipboard");
    document.execCommand = asks("a command of the document");
    document.addEventListener("copy", asks("a copy"));
    globalThis.Notification = asks("a notification") as never;
  });

  const now = await shows(page, clocks, "END");
  const rows: Cell[][] = WRITTEN.map(([, text]) => cells(0, text));
  // No cell is underlined or coloured as a link is.
  rows[LINK_ROW] = [...cells(0, "LINKED"), ...cells(7, `${ADDRESS}plain`)];
  expect(now.rows).toEqual([
    ...rows,
    cells(0, "END"),
    ...Array.from({ length: ROWS - rows.length - 1 }, () => []),
  ]);
  expect(now.columns).toBe(COLUMNS);
  await expect(page.locator("#terminal").locator("img, a, iframe, object, embed, video, audio")).toHaveCount(0);

  // The pointer rests on the text that came as a link, then on the address,
  // and clicks each. It reaches the terminal: the last click leaves the
  // keyboard there.
  for (const column of [2, 12]) {
    const { x, y } = await place(page, LINK_ROW, column);
    await page.mouse.move(x, y);
    await clocks.advance(1000);
    expect((await drawn(page)).rows[LINK_ROW]).toEqual(rows[LINK_ROW]);
    const pointer = await page.evaluate(
      ([x, y]) => getComputedStyle(document.elementFromPoint(x, y) as Element).cursor,
      [x, y],
    );
    expect(pointer).not.toBe("pointer");
    await page.mouse.click(x, y);
    await clocks.advance(1000);
  }

  expect(dialogs).toEqual([]);
  expect(opened).toEqual([]);
  expect(await page.evaluate(() => asked)).toEqual([]);
  expect(page.url()).toBe(address);
  expect(await page.title()).toBe(title);
  expect(context.pages()).toEqual([page]);
  expect(await input(page)).toEqual([]);
  // The control: what the user types does go out.
  await page.keyboard.type("x");
  expect(await input(page)).toEqual(["input x"]);
});
