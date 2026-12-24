// WLIM-06 (#1381): a session larger than `web.limits.show_bytes`, at the
// setting's smallest and largest value. The sizes are exact by construction,
// as in the Web layer's `web_large.rs`: a restoration writes a cell's
// characters as they are, so the size of a small one says how many bytes
// more the first cell must take for one of exactly the limit.
import type { Page } from "@playwright/test";
import { FRAME, choose, drawing, shows } from "../drawn";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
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

/** The cells that most of the bytes are in, one a row. */
const FILLED = 10;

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

  /** Has it write `output` on the normal screen, and then its next step's text, which is its title too. */
  async writes(output: string): Promise<void> {
    this.step += 1;
    await this.program.writes(
      `\x1b[?1049l${output}\x1b[?1049h\x1b[H${this.text}\x1b]2;${this.text}\x07`,
    );
  }
}

/** Waits until the list says the title of what `large` last drew. */
async function told(page: Page, clocks: Clocks, large: Large): Promise<void> {
  await drawing(clocks, `the list to say ${large.text}`, async () =>
    (await page.locator("#sessions").textContent())?.includes(large.text) ? true : undefined,
  );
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
      const other = await Program.start(web, "Other", used);
      await other.writes("other");
      const large = new Large(program);
      used.sessionText("LARGE STEP");
      // One row of history, and rows that will be long.
      const filled = (each: number) => `\x1b[H\x1b[2J${`\r\nx${MARK.repeat(each)}`.repeat(FILLED)}`;
      await large.writes(`older-1\x1b[999;1H\n${filled(0)}\x1b[H${cell(0)}`);
      await pair(page, web, clocks, used);
      await told(page, clocks, large);
      await choose(page, large.text);
      await shows(page, clocks, large.text);
      await expect(page.getByText(OLDER)).toBeHidden();
      const small = frames.latest.bytes;
      // What the row of history takes, from it to the screen's first row.
      const history = small.indexOf("\x1b[1;1H\x1b[0mx") - small.indexOf("\x1b[0molder-1");
      const each = Math.floor((limit - 65_536) / FILLED / 4);
      const room = limit - small.length - each * FILLED * 4 + history;
      const away = async () => {
        await choose(page, "Other");
        await shows(page, clocks, "other");
      };

      // The screen alone is one byte over the limit.
      await away();
      await large.writes(`${filled(each)}\x1b[H${cell(room + 1)}`);
      await told(page, clocks, large);
      const before = frames.shows.length;
      await choose(page, large.text);
      await expect(page.getByText(WORDS)).toBeVisible();
      await expect(page.locator("#control")).toHaveText("Controlling");
      await expect(page.locator("#error")).toBeEmpty();
      await expect(page.getByText(OLDER)).toBeHidden();
      await clocks.advance(FRAME);
      expect((await seen(page)).join("")).toBe("");
      await page.keyboard.type("UNSEEN-KEYS");
      expect(frames.shows.length).toBe(before);
      expect(frames.typed).toEqual([]);

      // Exactly at the limit it is shown by itself, with none of its history.
      await large.writes(`\x1b[H${cell(room)}`);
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
