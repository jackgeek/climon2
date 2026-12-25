// The copy panel as a user has it: its parts, the ways to it and what the
// page copies.
import { type Locator, type Page, expect } from "@playwright/test";
import { asked, tell } from "./fed";

declare global {
  /** What the page put on the clipboard, in order. */
  var copied: string[];
}

/** The copy panel of `page`, if it is open. */
export const copyPanel = (page: Page): Locator => page.getByRole("dialog", { name: "Select and copy" });
/** Its text, as lines. */
export const text = (page: Page): Locator => copyPanel(page).getByRole("textbox", { name: "Session text" });
/** Its text, as the cells of which a rectangle can be marked. */
export const grid = (page: Page): Locator => copyPanel(page).getByRole("group", { name: "Session text in cells" });
/** Its button `name`. */
export const push = (page: Page, name: "Refresh" | "Copy" | "Close"): Locator =>
  copyPanel(page).getByRole("button", { name, exact: true });
/** Its box `name`. */
export const box = (page: Page, name: "Strip decorations" | "Rectangle selection"): Locator =>
  copyPanel(page).getByRole("checkbox", { name });

/** Opens the copy panel of `page` from the toolbar. Its text has the keyboard then. */
export async function opensCopy(page: Page): Promise<void> {
  await page.locator("#toolbar").getByRole("button", { name: "Select and copy" }).click();
  await expect(text(page)).toBeFocused();
}

/**
 * Has the page keep what it copies in `copied`, and not on the clipboard of
 * the computer that the test runs on, which its user has in use. As in a
 * browser, only what the user just did copies anything. When it `refuses`,
 * nothing does.
 */
export async function keepsCopies(page: Page, refuses = false): Promise<void> {
  await page.addInitScript((refuses) => {
    globalThis.copied = [];
    navigator.clipboard.writeText = async (text) => {
      if (refuses || !navigator.userActivation.isActive) {
        throw new DOMException("not allowed", "NotAllowedError");
      }
      copied.push(text);
    };
  }, refuses);
}

/** What `page` copied since this was last asked. */
export const copies = (page: Page): Promise<string[]> => page.evaluate(() => copied.splice(0));

/** How many rows a part has: few enough for a message of the size that a page takes. */
const PART = 100;

/**
 * Answers the latest snapshot that a page of `fed` or `given` asked for, with
 * `rows` that do not wrap, in parts as the web monitor sends them. The panel
 * holds them then: a key that is pressed before that marks nothing.
 */
export async function snaps(page: Page, rows: string[], older = false): Promise<void> {
  const id = (await asked(page, "snapshot_take")).at(-1)?.id;
  const parts = Array.from({ length: Math.ceil(rows.length / PART) }, (_, number) => ({
    type: "part",
    id,
    number,
    rows: rows.slice(number * PART, (number + 1) * PART).map((text) => ({ text, wrapped: false })),
    last: (number + 1) * PART >= rows.length,
  }));
  await tell(page, [...parts, { type: "result", id, error: null, older_omitted: older }]);
  // Refresh can be pressed again once they are drawn.
  await expect(push(page, "Refresh")).toHaveAttribute("aria-disabled", "false");
}
