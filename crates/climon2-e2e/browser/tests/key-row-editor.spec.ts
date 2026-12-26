// WUI-12 (#1394): the editor of the key row, the tab Key row of Settings. Its
// expectations are written from that row of the acceptance document, from
// resolution #1139, items 48 to 52, resolution #1141, item 15, and
// resolution #1142, items 32 to 35. The web monitor is a real one where what
// it saves or tells other web views has a part. The mouse edits in all three
// browsers, and in Chromium a simulated finger does.
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { another, pair, signedIn } from "../pairing";
import { PHONE, type Point, Touch, device, inRow, middle as middleOf } from "../phone";
import { resizeWindow } from "../room";
import { toastGoes } from "../toast";

/** The default row (docs/for-humans/behaviour/web-monitor/preferences.md, "The key row"). */
const DEFAULT = [
  ..."sessions.large Esc Tab Ctrl Alt Shift Left Down Up Right PageUp PageDown Home End Delete prefix".split(" "),
  ..."web.compose web.copy web.font_smaller web.font_larger web.full_screen web.settings".split(" "),
];
const OUTSIDE = [...Array.from({ length: 12 }, (_, at) => `F${at + 1}`), "|", "/", "-", "~", ":"];
const SMALL = ["sessions.large", "Esc", "Tab", "Ctrl", "web.settings"];
const LIVE = [
  { ...PREFERENCES, key_row: SMALL },
  sessions([row("alpha", { title: "alpha" })]),
  { type: "selection", session: "alpha", view: "live", control: "controlling", message: null, older_omitted: false },
];

/** What the key row calls its buttons in the document, by their names in the preference. */
const BUTTONS: Record<string, string> = {
  "key-sessions": "sessions.large",
  "key-compose": "web.compose",
  "key-copy": "web.copy",
  "key-smaller-font": "web.font_smaller",
  "key-larger-font": "web.font_larger",
  "key-full-screen": "web.full_screen",
  "key-settings": "web.settings",
};

/** The names of the key row that `page` shows. */
async function keyRow(page: Page): Promise<string[]> {
  const shown = await page
    .locator("#key-row button:visible")
    .evaluateAll((all) => all.map((one) => (one as HTMLElement).dataset.key ?? one.id));
  return shown.map((name) => BUTTONS[name] ?? name);
}

/** The names in `group` of the editor. */
const names = (page: Page, group: "row" | "spare") =>
  page.locator(`#editor-${group} button`).evaluateAll((all) => all.map((one) => (one as HTMLElement).dataset.key));

/** The cell of the editor for `name`. */
const cell = (page: Page, name: string) => page.locator(`#pane-key-row [data-key="${name}"]`);

/** The middle of the cell of `name`, scrolled into sight. */
async function middle(page: Page, name: string): Promise<Point> {
  await cell(page, name).evaluate((one) => one.scrollIntoView({ block: "nearest" }));
  return middleOf(page, `#pane-key-row [data-key="${name}"]`);
}

/** Opens the editor from the toolbar, or from the key row where that has Settings. */
async function edits(page: Page): Promise<void> {
  await page.locator("#settings, #key-settings").filter({ visible: true }).click();
  await page.getByRole("tab", { name: "Key row" }).click();
  await expect(page.getByRole("tabpanel", { name: "Key row" })).toBeVisible();
}

/** Drags the key `name` with the mouse over the keys `over`, or a group, and lets it go there. */
async function drags(page: Page, name: string, ...over: string[]): Promise<void> {
  const from = await middle(page, name);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 5, from.y + 9);
  for (const one of over) {
    const to = await middle(page, one);
    await page.mouse.move(to.x, to.y, { steps: 4 });
  }
  await page.mouse.up();
}

const button = (page: Page, name: string) => page.locator("#pane-key-row").getByRole("button", { name, exact: true });

/** The rows that the page asked the web monitor to save. */
async function saved(page: Page): Promise<unknown[]> {
  return (await asked(page, "preference_set")).map(({ name, value }) => (name === "key_row" ? value : name));
}

test("WUI-12: each way of editing changes the row at once in every open web view, and it is saved @all", async ({ page, browser, web, clocks, used }, info) => {
  await device(page);
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await device(other);
  await pair(other, web, clocks, used);
  // The first page announces the other browser, and no longer.
  await expect(page.locator("#toast")).toBeVisible();
  await toastGoes(clocks, [page]);
  const views = [page, other];
  for (const view of views) {
    await edits(view);
    expect(await names(view, "row")).toEqual(DEFAULT);
    expect(await names(view, "spare")).toEqual(OUTSIDE);
  }
  await page.screenshot({ path: info.outputPath("wide.png") });
  let row = [...DEFAULT];
  const changes: [string, () => Promise<void>, (row: string[]) => string[]][] = [
    [
      "a tap on a key and on its place",
      async () => {
        await cell(page, "Shift").click();
        await cell(page, "Esc").click();
      },
      (row) => ["sessions.large", "Shift", ...row.filter((name) => name !== "Shift").slice(1)],
    ],
    ["a drag along the row", () => drags(page, "Shift", "Esc", "Tab"), (row) => [row[0], "Esc", "Tab", "Shift", ...row.slice(4)]],
    ["a drag out of the row", () => drags(page, "Home", "F1"), (row) => row.filter((name) => name !== "Home")],
    ["a drag into the row", () => drags(page, "|", "Tab"), (row) => [...row.slice(0, 2), "|", ...row.slice(2)]],
    [
      "the button that takes out",
      async () => {
        await cell(page, "Delete").click();
        await button(page, "Take out of the row").click();
      },
      (row) => row.filter((name) => name !== "Delete"),
    ],
    [
      "the button that adds",
      async () => {
        await cell(page, "F5").click();
        await button(page, "Add to the row").click();
      },
      (row) => [...row.slice(0, -1), "F5", "web.settings"],
    ],
    [
      "the buttons that move",
      async () => {
        await button(page, "Move right").click();
        await button(page, "Move left").click();
        await button(page, "Move left").click();
      },
      (row) => [...row.slice(0, -3), "F5", "web.full_screen", "web.settings"],
    ],
    [
      "Full screen, out of the row",
      async () => {
        await cell(page, "F5").click();
        await cell(page, "web.full_screen").click();
        await button(page, "Take out of the row").click();
      },
      (row) => row.filter((name) => name !== "web.full_screen"),
    ],
    ["Full screen, into the row by a drag", () => drags(page, "web.full_screen", "Ctrl"), (row) => row.flatMap((name) => (name === "Ctrl" ? ["web.full_screen", name] : [name]))],
    [
      "Settings and Sessions, which move",
      async () => {
        await cell(page, "web.settings").click();
        await cell(page, "sessions.large").click();
        await drags(page, "sessions.large", "Esc");
      },
      (row) => ["web.settings", "Esc", "sessions.large", ...row.slice(2, -1)],
    ],
  ];
  for (const [name, change, then] of changes) {
    await test.step(name, async () => {
      await change();
      row = then(row);
      for (const view of views) {
        await expect.poll(() => keyRow(view), name).toEqual(row);
        expect(await names(view, "row")).toEqual(row);
        expect((await names(view, "spare")).sort()).toEqual([...DEFAULT, ...OUTSIDE].filter((one) => !row.includes(one)).sort());
      }
    });
  }
  // The two that stay leave by no way, and a drag out of the row puts them back.
  for (const name of ["sessions.large", "web.settings"]) {
    await cell(page, name).click();
    await expect(button(page, "Take out of the row")).toHaveAttribute("aria-disabled", "true");
    await button(page, "Take out of the row").click({ force: true });
    await cell(page, name).click();
    await drags(page, name, "F1");
    expect(await names(page, "row")).toEqual(row);
  }
  // It was saved, and nobody is told otherwise.
  await other.reload();
  await signedIn(other);
  expect(await keyRow(other)).toEqual(row);
  await edits(other);
  // The default comes back, here by the other browser.
  await button(other, "Reset key row").click();
  for (const view of views) {
    await expect.poll(() => keyRow(view)).toEqual(DEFAULT);
    expect(await names(view, "row")).toEqual(DEFAULT);
    await expect(button(view, "Reset key row")).toHaveAttribute("aria-disabled", "true");
    await expect(view.locator("#toast")).toBeHidden();
  }
  await other.context().close();
});

test("WUI-12: every key there is can be in the row, and none is Paste @all", async ({ page, web, clocks, used }) => {
  await device(page);
  await pair(page, web, clocks, used);
  await edits(page);
  await expect(page.locator("#editor-full")).toBeHidden();
  for (const name of OUTSIDE) {
    await cell(page, name).click();
    await button(page, "Add to the row").click();
    await cell(page, name).click();
  }
  const all = [...DEFAULT.slice(0, -1), ...OUTSIDE, "web.settings"];
  await expect.poll(() => keyRow(page)).toEqual(all);
  await expect(page.getByText("Every key is in the row.")).toBeVisible();
  await expect(page.getByRole("button", { name: /paste/i })).toHaveCount(0);
  // The web monitor took each of them: it tells the same to a page that is loaded anew.
  await page.reload();
  await signedIn(page);
  expect(await keyRow(page)).toEqual(all);
});

test("WUI-12: an unknown name in the file is skipped, and Sessions and Settings are put back @all", async ({ page, web, clocks, used }) => {
  const file = join(web.home, "web-preferences.toml");
  await web.pause();
  await writeFile(file, 'version = 1\nkey_row = ["F5", "later", "Esc"]\n');
  await web.resume();
  await device(page);
  await pair(page, web, clocks, used);
  expect(await keyRow(page)).toEqual(["sessions.large", "F5", "Esc", "web.settings"]);
  await edits(page);
  expect(await names(page, "row")).toEqual(["sessions.large", "F5", "Esc", "web.settings"]);
  await expect(cell(page, "later")).toHaveCount(0);
  // Reading it changed nothing of the file. The user's change does.
  expect(await readFile(file, "utf8")).toContain('"later"');
  await cell(page, "Esc").click();
  await button(page, "Move left").click();
  await expect.poll(() => readFile(file, "utf8")).toContain('["sessions.large", "Esc", "F5", "web.settings"]');
});

test("WUI-12: the keyboard does all of it, and is told what it did @all", async ({ page, web }) => {
  await device(page);
  await fed(page, web, LIVE);
  await page.locator("#key-settings").focus();
  for (const key of ["Enter", "ArrowRight", "ArrowRight", "Tab"]) {
    await page.keyboard.press(key);
  }
  const says = page.locator("#pane-key-row").getByRole("status");
  const presses = async (...keys: string[]) => {
    for (const key of keys) {
      await page.keyboard.press(key);
    }
  };
  // The row is one stop, and the arrow keys go through it, round either end.
  await expect(cell(page, "sessions.large")).toBeFocused();
  await presses("End");
  await expect(cell(page, "web.settings")).toBeFocused();
  await presses("ArrowRight", "ArrowRight");
  await expect(cell(page, "Esc")).toBeFocused();
  await presses("Enter");
  await expect(cell(page, "Esc")).toHaveAttribute("aria-pressed", "true");
  await expect(says).toHaveText("Esc is picked. It is 2 of 5 in the row.");
  // On to its place.
  await presses("ArrowRight", "ArrowRight", "Space");
  await expect(says).toHaveText("Esc is 4 of 5 in the row.");
  expect(await names(page, "row")).toEqual(["sessions.large", "Tab", "Ctrl", "Esc", "web.settings"]);
  await expect(cell(page, "Ctrl")).toBeFocused();
  // The next stops are what can be done with a picked key, and each keeps the keyboard.
  await presses("Enter", "Tab");
  await expect(button(page, "Move left")).toBeFocused();
  await presses("Enter", "Enter", "Enter");
  await expect(says).toHaveText("Ctrl is 1 of 5 in the row.");
  await expect(button(page, "Move left")).toBeFocused();
  await expect(button(page, "Move left")).toHaveAttribute("aria-disabled", "true");
  await presses("Tab", "Enter");
  await expect(says).toHaveText("Ctrl is 2 of 5 in the row.");
  await presses("Tab", "Enter");
  await expect(says).toHaveText("Ctrl is out of the row.");
  await expect(button(page, "Take out of the row")).toBeFocused();
  // To the keys that are not in the row, and back to add one.
  await presses("Tab", "Tab", "ArrowRight", "Enter");
  await expect(says).toHaveText("F2 is picked. It is not in the row.");
  await presses("Shift+Tab", "Shift+Tab", "Enter");
  await expect(says).toHaveText("F2 is 4 of 5 in the row.");
  await presses("Tab", "Enter");
  await expect(says).toHaveText("The key row is the default one.");
  expect(await saved(page)).toEqual([
    ["sessions.large", "Tab", "Ctrl", "Esc", "web.settings"],
    ["sessions.large", "Ctrl", "Tab", "Esc", "web.settings"],
    ["Ctrl", "sessions.large", "Tab", "Esc", "web.settings"],
    ["sessions.large", "Ctrl", "Tab", "Esc", "web.settings"],
    ["sessions.large", "Tab", "Esc", "web.settings"],
    ["sessions.large", "Tab", "Esc", "F2", "web.settings"],
    DEFAULT,
  ]);
  // What was picked and said is so no more when it is opened again.
  await presses("Shift+Tab", "Shift+Tab", "Shift+Tab", "Shift+Tab", "Enter", "Escape");
  await edits(page);
  await expect(says).toBeEmpty();
  await expect(page.locator('#pane-key-row [aria-pressed="true"]')).toHaveCount(0);
});

test("WUI-12: each key and button has a name and room for a finger, in both layouts @all", async ({ page, web }) => {
  await fed(page, web, [{ ...PREFERENCES, key_row: DEFAULT }, ...LIVE.slice(1)]);
  await edits(page);
  for (const { width, height } of [{ width: 1280, height: 720 }, PHONE]) {
    await resizeWindow(page, width, height);
    const sizes = new Set<string>();
    for (const one of await page.locator("#pane-key-row button").all()) {
      const { width = 0, height = 0 } = (await one.boundingBox()) ?? {};
      expect(Math.min(width, height)).toBeGreaterThanOrEqual(44);
      if ((await one.getAttribute("data-key")) !== null) {
        expect(await one.getAttribute("aria-label")).toBeTruthy();
        sizes.add([width, height].map(Math.round).join());
      }
    }
    // Cells of one size, a browser's rounding aside.
    expect(sizes.size).toBeLessThanOrEqual(2);
    // Nothing is wider than the panel.
    expect(await page.locator("#pane-key-row").evaluate((pane) => pane.scrollWidth - pane.clientWidth)).toBe(0);
  }
  for (const name of ["Sessions and commands", "Page up", "Left", "Select and copy", "Larger font", "F12", "|"]) {
    await expect(button(page, name)).toHaveCount(1);
  }
});

test("WUI-12: what another web view does while a key is dragged lets it fall back @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await edits(page);
  const [from, to] = [await middle(page, "Esc"), await middle(page, "Ctrl")];
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 3 });
  expect(await names(page, "row")).toEqual(["sessions.large", "Tab", "Ctrl", "Esc", "web.settings"]);
  await tell(page, [{ ...PREFERENCES, key_row: ["sessions.large", "Esc", "F1", "web.settings"] }]);
  await page.mouse.up();
  expect(await names(page, "row")).toEqual(["sessions.large", "Esc", "F1", "web.settings"]);
  await expect(page.locator('#pane-key-row [aria-pressed="true"]')).toHaveCount(0);
  expect(await saved(page)).toEqual([]);
  // The next drag is one again.
  await drags(page, "F1", "Esc");
  expect(await saved(page)).toEqual([["sessions.large", "F1", "Esc", "web.settings"]]);
});

test("WUI-12: a finger picks, places and drags on a phone, and closes and scrolls nothing by that", async ({ page, web }, info) => {
  await fed(page, web, [{ ...PREFERENCES, key_row: DEFAULT }, ...LIVE.slice(1)]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await touch.taps(await inRow(page.locator("#key-settings")));
  await touch.taps(await inRow(page.locator("#tab-key-row")));
  await expect(page.locator("#editor-row")).toBeVisible();
  // Every key is in sight at once, so that a finger can drag one to any place.
  const [pane, last] = [await page.locator("#pane-key-row").boundingBox(), await cell(page, ":").boundingBox()];
  expect(last && pane && last.y + last.height <= pane.y + pane.height).toBe(true);
  await touch.taps(await middle(page, "Tab"));
  await expect(cell(page, "Tab")).toHaveAttribute("aria-pressed", "true");
  await page.screenshot({ path: info.outputPath("phone-picked.png") });
  await touch.taps(await middle(page, "Esc"));
  let row = ["sessions.large", "Tab", "Esc", ...DEFAULT.slice(3)];
  expect(await saved(page)).toEqual([row]);
  expect(await keyRow(page)).toEqual(row);
  const scrolled = () => page.locator("#pane-key-row").evaluate((pane) => pane.scrollTop);
  const before = await scrolled();
  // Along the row, out of it, and into it.
  await touch.draws(await middle(page, "Tab"), await middle(page, "Alt"));
  row = ["sessions.large", "Esc", "Ctrl", "Alt", "Tab", ...DEFAULT.slice(5)];
  expect(await keyRow(page)).toEqual(row);
  await touch.draws(await middle(page, "End"), await middle(page, "F3"));
  row = row.filter((name) => name !== "End");
  expect(await keyRow(page)).toEqual(row);
  await touch.draws(await middle(page, "F5"), await middle(page, "Ctrl"));
  expect(await names(page, "row")).toContain("F5");
  expect(await keyRow(page)).toEqual(await names(page, "row"));
  expect(await scrolled()).toBe(before);
  await expect(page.locator("#settings-panel")).toBeVisible();
  // The browser does not take the tap that follows a drag for one that ends a fling.
  await touch.taps(await middle(page, "F5"));
  await expect(cell(page, "F5")).toHaveAttribute("aria-pressed", "true");
  await touch.taps(await inRow(button(page, "Take out of the row")));
  expect(await keyRow(page)).toEqual(row);
  await page.screenshot({ path: info.outputPath("phone.png") });
});
