// Snapshot mode, for a test: how it is turned on, what its picture says, and
// what is selected in it with the mouse.
import { type Page, expect } from "@playwright/test";
import { BINDINGS, tell } from "./fed";

/** The key that a test binds Toggle snapshot mode to: it has none by default. */
export const TOGGLE = "Alt+s";
/** The key that a test binds Copy selection to. */
export const COPY = "Alt+c";

/** The default keys, with a key for each of the two commands. */
export const KEYS = {
  ...BINDINGS,
  commands: BINDINGS.commands.map((command) => {
    const key = { "session.snapshot": "Alt+S", "selection.copy": "Alt+C" }[command.id];
    return key ? { ...command, keys: [{ key, source: "settings", warnings: [] }] } : command;
  }),
};

export const picture = (page: Page) => page.locator("#picture");

/** Turns the mode on in `page`, a fed one, by its key. */
export async function freezes(page: Page): Promise<void> {
  await tell(page, [KEYS]);
  await page.keyboard.press(TOGGLE);
  await expect(picture(page)).toBeVisible();
  await expect(picture(page)).toBeFocused();
}

/** Where the character `at` of the first text of the picture that holds `text` is, counted from `text` on: its middle. */
function spot(page: Page, text: string, at: number): Promise<{ x: number; y: number; width: number }> {
  return page.evaluate(
    ({ text, at }) => {
      const texts = document.createTreeWalker(document.getElementById("picture") as HTMLElement, NodeFilter.SHOW_TEXT);
      for (let node = texts.nextNode() as Text | null; node; node = texts.nextNode() as Text | null) {
        const found = node.data.indexOf(text);
        if (found >= 0) {
          const range = document.createRange();
          range.setStart(node, found + at);
          range.setEnd(node, found + at + 1);
          const { left, top, width, height } = range.getBoundingClientRect();
          return { x: left + width / 2, y: top + height / 2, width };
        }
      }
      throw new Error(`the picture has no ${text}`);
    },
    { text, at },
  );
}

/** Drags the mouse over the picture, from the first character of `from` to the last one of `to`. */
export async function marks(page: Page, from: string, to = from): Promise<void> {
  const [start, end] = [await spot(page, from, 0), await spot(page, to, to.length - 1)];
  await page.mouse.move(start.x - start.width / 2 + 1, start.y);
  await page.mouse.down();
  await page.mouse.move(end.x, end.y, { steps: 4 });
  await page.mouse.move(end.x + end.width / 2 - 0.5, end.y);
  await page.mouse.up();
}
