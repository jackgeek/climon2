// The status items of the header and of the strip (#1347): which show, in
// what order and at what width, and which go when there is no room. The test
// feeds the page what the web monitor would tell it. At the end a real one
// reads the two settings from its configuration file.
import type { Page } from "@playwright/test";
import { PREFERENCES, SETUP, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { resizeWindow } from "../room";
import { shown } from "../shown";

type Item = { item: string; width?: number | string };

const LONG = "a very long title that goes on, past every edge there is, as a build does with its arguments";
const HEADER = "#header-items";
const STRIP = "#strip-items";
/** The least that a label without a width is cut to. */
const LEAST = 64;

function selection(rest: object = {}): object {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  return { type: "selection", session: "1", ...live, ...rest };
}

/** The two settings as `setup` has them. */
function setup(header_items: Item[] | null, strip_items: Item[] | null = null): object {
  return { ...SETUP, header_items, strip_items };
}

/** A session that is listed as `rest` says. */
function session(rest: object = {}): object {
  const plain = { name: "api", title: "vim", state: "needs_attention", status: "Needs attention" };
  return sessions([row("1", { colour: "bright-blue", ...plain, ...rest })]);
}

/** The items to be seen in `host`, in the order they are drawn, each with its text, its place and whether it is cut. */
function drawn(page: Page, host: string) {
  return page.locator(host).evaluate((host) => {
    const { left: start, right: end } = host.getBoundingClientRect();
    return [...host.children]
      .filter((item) => item.getClientRects().length > 0)
      .map((item) => {
        const { left, width, right } = item.getBoundingClientRect();
        // The text is the last part: a label has its machine before it.
        const text = item.lastElementChild as HTMLElement;
        return {
          id: item.id,
          text: text.textContent,
          left: left - start,
          width,
          cut: text.scrollWidth > text.clientWidth,
          inside: right <= end,
        };
      })
      .sort((one, other) => one.left - other.left);
  });
}

/** The texts of the items to be seen in `host`, in order. */
async function texts(page: Page, host: string): Promise<(string | null)[]> {
  return (await drawn(page, host)).map(({ text }) => text);
}

test("WUI-07: unset, each layout shows its default items in order @all", async ({ page, web }) => {
  const wrong = selection({ control: "not_controlling", message: "Connection lost" });
  await fed(page, web, [setup(null), PREFERENCES, session(), wrong]);
  await resizeWindow(page, 1200, 600);
  const said = ["api • vim", "Needs attention", "Not controlling", "Direct", "Connection lost"];
  expect(await texts(page, HEADER)).toEqual(said);
  // The label has the session's colour, and the status the pill of its row.
  await expect(page.locator("#label .label")).toHaveCSS("color", "rgb(140, 200, 255)");
  const pill = page.locator("#status bdi");
  await expect(pill).toHaveCSS("color", "rgb(27, 21, 3)");
  await expect(pill).toHaveCSS("background-color", "rgb(217, 180, 95)");
  await tell(page, [session({ colour: null, state: "running", status: "Running" }), selection()]);
  await expect(pill).toHaveCSS("background-color", "rgb(34, 61, 39)");
  await expect(page.locator("#label .label")).toHaveCSS("color", "rgb(216, 219, 226)");
  // What has nothing to show takes no room.
  expect(await texts(page, HEADER)).toEqual(["api • vim", "Running", "Controlling", "Direct"]);

  await resizeWindow(page, 390, 844);
  expect(await texts(page, STRIP)).toEqual(["api • vim", "Running"]);
  await tell(page, [wrong]);
  expect(await texts(page, STRIP)).toEqual(["api • vim", "Running", "Not controlling"]);
  await tell(page, [selection({ view: "history", control: "history", message: "Succeeded · read-only history" })]);
  expect(await texts(page, STRIP)).toEqual(["api • vim", "Running", "Read-only"]);
  await tell(page, [selection({ session: null, view: "none", control: null })]);
  expect(await texts(page, STRIP)).toEqual(["No session selected"]);
});

test("WUI-07: an empty list hides all seven, but no way to the sessions with them @all", async ({ page, web }) => {
  const wrong = selection({ control: "not_controlling", message: "Connection lost" });
  await fed(page, web, [setup([], []), { ...PREFERENCES, sidebar: "closed" }, session(), wrong]);
  await resizeWindow(page, 1200, 600);
  expect(await texts(page, HEADER)).toEqual([]);
  await expect(page.locator("#links")).toBeHidden();
  await expect(page.locator("#commands")).toBeVisible();
  await page.getByRole("button", { name: "Show sessions" }).click();
  await expect(page.locator("#sidebar")).toBeVisible();

  await resizeWindow(page, 390, 844);
  expect(await texts(page, STRIP)).toEqual([]);
  // The strip stays, with its button at the right as before.
  const button = page.getByRole("button", { name: "Sessions and commands" });
  expect(await button.evaluate((button) => innerWidth - button.getBoundingClientRect().right)).toBe(4);
  await button.click();
  await expect(page.getByRole("tab", { name: "Sessions" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Commands" })).toBeVisible();
});

test("WUI-07: a list shows its items in its order, each at the width it sets @all", async ({ page, web }) => {
  const list = [
    { item: "palette_hint", width: 50 },
    { item: "status", width: 200 },
    { item: "error", width: "10%" },
    { item: "key_mode" },
    { item: "links", width: 50 },
    { item: "label", width: 120 },
  ];
  await fed(page, web, [{ ...setup(list, list), show_key_hints: false }, PREFERENCES, session({ title: LONG }), selection()]);
  for (const [width, host, gap] of [
    [1200, HEADER, 12],
    [690, STRIP, 8],
  ] as const) {
    await resizeWindow(page, width, 600);
    const [status, error, mode, label, ...rest] = await drawn(page, host);
    const room = await page.locator(host).evaluate((host) => Math.floor(host.getBoundingClientRect().width));
    expect(rest).toEqual([]);
    expect(status).toMatchObject({ text: "Needs attention", left: 0, width: 200, cut: false });
    // One that is blank keeps its room, but for the hint: no key is named here.
    expect(error).toMatchObject({ text: "", left: 200 + gap, width: Math.floor(room / 10) });
    expect(mode).toMatchObject({ text: "Direct", left: error.left + error.width + gap, cut: false });
    expect(label).toMatchObject({ text: `api • ${LONG}`, width: 120, cut: true });
    expect(label.left).toBe(mode.left + mode.width + gap);
  }
});

test("WUI-07: a strip that lists them shows the key mode and what is wrong", async ({ page, web }) => {
  const list = [{ item: "error" }, { item: "key_mode" }];
  await fed(page, web, [setup(null, list), PREFERENCES, session(), selection({ message: "Connection lost" })]);
  await resizeWindow(page, 390, 844);
  expect(await texts(page, STRIP)).toEqual(["Connection lost", "Direct"]);
});

for (const [host, wide_from_px] of [
  [HEADER, 320],
  [STRIP, 4096],
] as const) {
  test(`WUI-07: a row that grows narrow cuts the label first, then drops from the end: ${host} @all`, async ({ page, web }) => {
    const list = ["label", "status", "control", "key_mode"].map((item) => ({ item }));
    const settings = { ...setup(list, list), wide_from_px };
    const chosen = selection({ control: "acquiring" });
    await fed(page, web, [settings, { ...PREFERENCES, sidebar: "closed" }, session({ title: LONG }), chosen]);
    const all = [`api • ${LONG}`, "Needs attention", "Acquiring", "Direct"];
    await resizeWindow(page, 1600, 600);
    const [whole, ...natural] = await drawn(page, host);
    expect(whole.cut).toBe(false);
    const counts: number[] = [];
    for (let width = 1200; width >= 320; width -= 5) {
      await resizeWindow(page, width, 600);
      const [label, ...others] = await drawn(page, host);
      expect([label, ...others].map(({ text }) => text), `${width}`).toEqual(all.slice(0, others.length + 1));
      expect([label, ...others].every(({ inside }) => inside), `${width}`).toBe(true);
      // The others are whole for as long as they are there.
      expect(others.map(({ width, cut }) => ({ width, cut })), `${width}`).toEqual(
        natural.slice(0, others.length).map(({ width }) => ({ width, cut: false })),
      );
      // One is gone only where the label at its least left it no room.
      const gone = natural[others.length];
      if (gone) {
        const room = await page.locator(host).evaluate((host) => host.getBoundingClientRect().width);
        const gap = host === HEADER ? 12 : 8;
        const kept = others.reduce((sum, { width }) => sum + gap + width, LEAST);
        expect(kept + gap + gone.width, `${width}`).toBeGreaterThan(Math.floor(room));
      }
      counts.push(others.length);
    }
    expect(counts[0]).toBe(3);
    expect(counts.at(-1)).toBeLessThan(3);
    expect([...counts].sort((one, other) => other - one)).toEqual(counts);
  });
}

test("WUI-07: with the default items a long message leaves the label its least, and is cut itself @all", async ({ page, web }) => {
  const long = selection({ message: "m".repeat(300) });
  await fed(page, web, [setup(null), PREFERENCES, session({ title: LONG }), long]);
  await resizeWindow(page, 1200, 600);
  const [label, status, control, mode, error] = await drawn(page, HEADER);
  expect(label).toMatchObject({ width: LEAST, cut: true });
  expect([status, control, mode].map(({ cut }) => cut)).toEqual([false, false, false]);
  expect(error).toMatchObject({ text: "m".repeat(300), cut: true, inside: true });
});

test("WUI-07: a text that is written from the right is cut at its end", async ({ page, web }) => {
  const list = [{ item: "label", width: 100 }];
  await fed(page, web, [setup(list), PREFERENCES, session({ name: "שלום", title: "עולם ".repeat(20) }), selection()]);
  await resizeWindow(page, 1200, 600);
  expect(await drawn(page, HEADER)).toMatchObject([{ width: 100, cut: true }]);
  const text = page.locator("#label .label");
  // Its beginning, at the right, is in sight.
  const first = await text.evaluate((text) => {
    const range = document.createRange();
    range.setStart(text.firstChild as Text, 0);
    range.setEnd(text.firstChild as Text, 1);
    return range.getBoundingClientRect().right - text.getBoundingClientRect().right;
  });
  expect(Math.abs(first)).toBeLessThan(1);
});

test.describe("with the settings in the configuration file", () => {
  test.use({
    settings: [
      'web.header.items = [{ item = "status", width = 160 }, { item = "label", width = "20%" }]',
      "web.strip.items = []",
    ],
  });

  test("WUI-07: both layouts follow their own setting", async ({ page, web, clocks, used }) => {
    await shown(page, web, clocks, used);
    await resizeWindow(page, 1200, 600);
    const [status, label, ...rest] = await drawn(page, HEADER);
    expect(rest).toEqual([]);
    expect(status).toMatchObject({ id: "status", width: 160 });
    expect(label.id).toBe("label");
    await resizeWindow(page, 390, 844);
    expect(await texts(page, STRIP)).toEqual([]);
    await expect(page.locator("#strip-sessions")).toBeVisible();
  });
});
