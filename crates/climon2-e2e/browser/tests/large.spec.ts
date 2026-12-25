// WLIM-06 (#1381): a session larger than `web.limits.show_bytes`, at the
// setting's smallest and largest value. The sizes are exact by construction,
// as in the Web layer's `web_large.rs`: a restoration writes a cell's
// characters as they are, so the size of a small one says how many bytes
// more the first cell must take for one of exactly the limit.
import type { Page } from "@playwright/test";
import { FRAME, choose, drawing, shows } from "../drawn";
import { Frames } from "../frames";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { pair } from "../pairing";
import { Program } from "../program";
import { seen } from "../scrolling";

const WORDS = "This session's screen is too large to show here";
const OLDER = "Older history is not shown";

/** A character of four bytes that takes no cell: it is drawn with the one before it. */
const MARK = "\u{e0100}";
/** Characters of one cell, each a byte longer than the one before. */
const LETTERS = ["x", "\u00e9", "\u0e01", "\u{10300}"];

/** One cell that takes `more` bytes more than the letter `x`. */
const cell = (more: number) => LETTERS[more % 4] + MARK.repeat(Math.floor(more / 4));

/** The rows below the first that most of the bytes are in, and the cells of each. */
const ROWS = 10;
const CELLS = 60;
/** About how many bytes the program writes at once: its daemon lets go of a client with 16 MiB waiting. */
const AT_ONCE = 1 << 21;

/**
 * A program whose normal screen, which a restoration holds too, takes the
 * bytes. Over it is the alternate screen with one short text, so that the
 * browser never has a cell of many thousand marks to draw.
 */
class Large {
  private step = 0;

  constructor(private readonly program: Program) {}

  /** What it shows now, always as long. */
  get text(): string {
    return `LARGE STEP ${String(this.step).padStart(2, "0")}`;
  }

  /** Has it write `output` on the normal screen, and then its next step's text, which is its title too. The cursor ends in one place, so that it changes no size. */
  async writes(output: string): Promise<void> {
    this.step += 1;
    await this.program.writes(
      `\x1b[?1049l${output}\x1b[24;1H\x1b[?1049h\x1b[H${this.text}\x1b]2;${this.text}\x07`,
    );
  }

  /** Has it write the letter `x` with `each` marks in every cell that is filled, and waits until `page` lists that. */
  async fills(page: Page, each: number): Promise<void> {
    const cells = Array.from(
      { length: ROWS * CELLS },
      (_, at) => `\x1b[${2 + Math.floor(at / CELLS)};${1 + (at % CELLS)}H${cell(4 * each)}`,
    );
    const part = Math.ceil(AT_ONCE / cells[0].length);
    for (let from = 0; from < cells.length; from += part) {
      await this.writes(cells.slice(from, from + part).join(""));
      await this.listed(page);
    }
  }

  /** Waits until `page` lists the session with the title of what it last drew. No time passes. */
  async listed(page: Page): Promise<void> {
    await expect(page.locator("#sessions")).toContainText(this.text);
  }
}

for (const [size, limit] of [
  ["smallest", 1_048_576],
  ["largest", 67_108_864],
] as const) {
  test.describe(`with the ${size} limit`, () => {
    test.use({
      settings: [
        `web.limits.show_bytes = ${limit}`,
        // The monitor library counts more for each mark than its bytes.
        "monitor.limits.memory.total_bytes = 4294967296",
        "monitor.limits.memory.client_bytes = 2147483648",
      ],
    });

    test("WLIM-06: a screen over it is said to be too large and one exactly at it is shown", async ({ page, web, clocks, used }) => {
      const frames = new Frames(page);
      const program = await Program.start(web, "Fixture", used);
      const large = new Large(program);
      used.sessionText("LARGE STEP");
      await program.writes("older-1");
      await pair(page, web, clocks, used);
      // At the page's size from here on: a session that grows takes rows out of its history.
      await choose(page, "Fixture");
      await shows(page, clocks, "older-1");
      // That text as the one row of history, and the picture with a letter in each cell.
      await large.writes(`\x1b[999;1H\n\x1b[H${cell(0)}`);
      await large.fills(page, 0);
      await shows(page, clocks, large.text);
      await choose(page, large.text);
      await drawing(clocks, "the show of the small picture", async () =>
        frames.shows.length === 2 && frames.drew(large.text) ? true : undefined,
      );
      const small = frames.latest.bytes;
      // What the row of history takes, from it to the screen's first row.
      const history = small.indexOf("\x1b[1;1H\x1b[0mx") - small.indexOf("\x1b[0molder-1");
      expect(history).toBeGreaterThan(8);
      const each = Math.floor((limit - 65_536) / (ROWS * CELLS * 4));
      const room = limit - (small.length - history) - each * ROWS * CELLS * 4;

      // The screen alone is one byte over the limit. The page's time stands
      // still while it grows, so the page draws none of that and may fall
      // behind. It is told how its session stands once it draws again.
      await large.fills(page, each);
      await large.writes(`\x1b[H${cell(room + 1)}`);
      await large.listed(page);
      const before = frames.shows.length;
      await choose(page, large.text);
      await drawing(clocks, "the words", async () =>
        (await page.getByText(WORDS).isVisible()) ? true : undefined,
      );
      await page.screenshot({ path: test.info().outputPath("too-large.png") });
      await expect(page.locator("#control")).toHaveText("Controlling");
      await expect(page.locator("#error")).toBeEmpty();
      await expect(page.getByRole("button", { name: "Take control" })).toBeHidden();
      await expect(page.getByText(OLDER, { exact: true })).toBeHidden();
      await clocks.advance(FRAME);
      expect((await seen(page)).join("")).toBe("");
      await page.keyboard.type("UNSEEN-KEYS");
      expect(frames.shows.length).toBe(before);
      expect(frames.typed).toEqual([]);

      // Exactly at the limit it is shown by itself, with none of its history.
      await large.writes(`\x1b[H${cell(room)}`);
      // The picture is read only once it is whole: until then its largest cells are on it.
      await drawing(clocks, "the show that fits", async () =>
        frames.shows.length > before && frames.drew(large.text) ? true : undefined,
      );
      await shows(page, clocks, large.text);
      await expect(page.getByText(WORDS)).toBeHidden();
      expect(frames.shows.length).toBe(before + 1);
      expect(frames.latest.bytes.length).toBe(limit);
      expect(frames.latest.bytes.slice(0, 1024)).not.toContain("older-1");
      await page.keyboard.type("k");
      await program.gets("k");
    });
  });
}

test("WLIM-06: a picture that came with none of its history says so over its newest output", async ({ page, web, clocks }) => {
  await given(page, web, "newest", true);
  await shows(page, clocks, "newest");
  const older = page.getByText(OLDER, { exact: true });
  await expect(older).toBeVisible();
  await expect(page.getByRole("button", { name: "Live" })).toBeHidden();
  await expect(page.locator("#control")).toHaveText("Controlling");
  await page.screenshot({ path: test.info().outputPath("none-of-its-history.png") });
  // It takes neither a click nor the keyboard from the session.
  const under = await older.evaluate((line) => {
    const { x, y, width, height } = line.getBoundingClientRect();
    return document.elementFromPoint(x + width / 2, y + height / 2)?.closest("#history, #terminal")?.id;
  });
  expect(under).toBe("terminal");
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await page.keyboard.type("k");
  expect(await input(page)).toEqual(["input k"]);
  // A program that clears its history has none that is not shown.
  await page.evaluate(() => gives("\x1b[2J\x1b[3J\x1b[Hcleared"));
  await shows(page, clocks, "cleared");
  await expect(older).toBeHidden();
});
