// WUI-09 (#1346): Settings is one panel with five tabs, docked to the right
// edge in the wide layout and a sheet of one height on a phone. Its
// expectations are written from that row, from resolution #1139, items 6, 7
// and 16, and from resolution #1141, item 15. The notification switches, and
// what is said in a browser that refuses them, are #1424's.
import type { Page } from "@playwright/test";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { pair } from "../pairing";
import { SETTINGS, opens } from "../panels";
import { PHONE, Touch, middle, takesText } from "../phone";
import { resizeWindow } from "../room";

const PANEL = "#settings-panel";
const NAMES = ["This browser", "Notifications", "Key row", "Paired browsers", "Passkeys"];

/** A web view that shows the session `alpha`. */
const LIVE = [
  PREFERENCES,
  sessions([row("alpha", { title: "alpha" })]),
  { type: "selection", session: "alpha", view: "live", control: "controlling", message: null, older_omitted: false },
];

/** Where `selector` is, in CSS pixels. */
async function box(page: Page, selector: string) {
  const found = await page.locator(selector).boundingBox();
  if (!found) {
    throw new Error(`${selector} is not to be seen`);
  }
  return found;
}

/** Waits until all of `selector` is within the phone's width. A browser scrolls by whole pixels, and a tab begins and ends between two. */
async function inSight(page: Page, selector: string): Promise<void> {
  const beyond = async () => {
    const { x, width } = await box(page, selector);
    return Math.max(-x, x + width - PHONE.width);
  };
  await expect.poll(beyond, selector).toBeLessThan(1);
}

/** The tab of Settings that is chosen, which alone shows what it holds and is reached with Tab. */
async function shows(page: Page, name: string): Promise<void> {
  const tabs = page.locator(PANEL).getByRole("tab");
  await expect(tabs).toHaveText(NAMES);
  const at = NAMES.indexOf(name);
  for (const [other, tab] of (await tabs.all()).entries()) {
    await expect(tab).toHaveAttribute("aria-selected", `${other === at}`);
    await expect(tab).toHaveAttribute("tabindex", other === at ? "0" : "-1");
  }
  await expect(page.locator(PANEL).getByRole("tabpanel")).toHaveCount(1);
  await expect(page.getByRole("tabpanel", { name, exact: true }).locator(SETTINGS[at].shows)).toBeVisible();
}

test("WUI-09: in the wide layout Settings is docked to the right edge, and its text never wraps @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await expect(page.locator("#load-screen")).toBeHidden();
  const terminal = await box(page, "#terminal");
  for (const width of [1280, 1000, 720]) {
    await resizeWindow(page, width, 720);
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await shows(page, "This browser");
    const header = await box(page, "#header");
    const lines = new Set<number>();
    for (const name of NAMES) {
      await page.getByRole("tab", { name, exact: true }).click();
      await shows(page, name);
      const panel = await box(page, PANEL);
      expect(panel).toMatchObject({ y: 0, height: 720 });
      expect(panel.width).toBeCloseTo(Math.min(880, width * 0.92), 0);
      expect(panel.x + panel.width).toBeCloseTo(width, 0);
      // Its heading is in one band with the header, also where that has folded.
      expect((await box(page, `${PANEL} .heading`)).height).toBeCloseTo(header.height, 0);
      lines.add((await box(page, `#${SETTINGS[NAMES.indexOf(name)].tab}`)).height);
    }
    expect(lines.size).toBe(1);
    await page.keyboard.press("Escape");
    await expect(page.locator(PANEL)).toBeHidden();
  }
  await resizeWindow(page, 1280, 720);
  // The session under it kept its size, and nothing was chosen.
  expect(await box(page, "#terminal")).toEqual(terminal);
  expect(await asked(page, "preference_set")).toEqual([]);
});

test("WUI-09: on a phone Settings is a sheet of one height, and its tabs are in sight as they are chosen @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await expect(page.locator("#load-screen")).toBeHidden();
  await opens(page, SETTINGS[0], PHONE);
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  const sheet = await box(page, PANEL);
  expect(sheet).toMatchObject({ x: 0, width: PHONE.width });
  expect(sheet.y).toBeGreaterThan(0);
  expect(sheet.y + sheet.height).toBeCloseTo(PHONE.height, 0);
  const strip = await box(page, "#settings-tabs");
  await page.locator("#tab-this-browser").focus();
  // The arrow keys go round either end.
  for (const [key, names] of [
    ["ArrowRight", [...NAMES.slice(1), NAMES[0]]],
    ["ArrowLeft", [...NAMES].reverse()],
    ["End", ["Passkeys"]],
    ["Home", ["This browser"]],
  ] as const) {
    for (const name of names) {
      await page.keyboard.press(key);
      await shows(page, name);
      const tab = page.getByRole("tab", { name, exact: true });
      await expect(tab).toBeFocused();
      await inSight(page, `#${SETTINGS[NAMES.indexOf(name)].tab}`);
      expect(await box(page, PANEL), name).toEqual(sheet);
      expect(await box(page, "#settings-tabs"), name).toEqual(strip);
    }
  }
  // It stays open, at its tab, as the layout changes.
  await page.keyboard.press("End");
  await resizeWindow(page, 1280, 720);
  await shows(page, "Passkeys");
  await resizeWindow(page, PHONE.width, PHONE.height);
  await shows(page, "Passkeys");
  await inSight(page, "#tab-passkeys");
  // Opened again it begins with the first.
  await page.keyboard.press("Escape");
  await opens(page, SETTINGS[0], PHONE);
  await shows(page, "This browser");
});

test("WUI-09: the keyboard opens Settings, walks it and has its place back @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  const button = page.getByRole("button", { name: "Settings", exact: true });
  await button.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#tab-this-browser")).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await shows(page, "Notifications");
  // The five tabs are one stop.
  await page.keyboard.press("Tab");
  await expect(page.locator("#close-settings")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.locator("#tab-notifications")).toBeFocused();
  // No command of the page runs under it.
  await page.keyboard.press("Control+g");
  await expect(page.locator("#list")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.locator(PANEL)).toBeHidden();
  await expect(button).toBeFocused();
});

test("WUI-09: a finger opens Settings from the end of the key row, and no on-screen keyboard comes up", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await expect(page.locator("#load-screen")).toBeHidden();
  const touch = await Touch.on(page);
  await touch.primary(true);
  for (const { width, height } of [PHONE, { width: 1280, height: 720 }]) {
    await resizeWindow(page, width, height);
    const key = await box(page, "#key-settings");
    const [strip, last] = [await box(page, "#key-row"), page.locator("#key-row button").last()];
    await expect(last).toHaveAttribute("id", "key-settings");
    expect(strip.x + strip.width - (key.x + key.width)).toBeLessThan(10);
    await touch.taps(await middle(page, "#key-settings"));
    await shows(page, "This browser");
    await touch.taps(await middle(page, "#tab-notifications"));
    await shows(page, "Notifications");
    if (width === PHONE.width) {
      // The strip of tabs goes sideways under the finger.
      const { y } = await middle(page, "#tab-notifications");
      await touch.draws({ x: 300, y }, { x: 40, y });
      await inSight(page, "#tab-passkeys");
      await touch.taps(await middle(page, "#tab-passkeys"));
      await shows(page, "Passkeys");
    }
    await touch.taps(await middle(page, "#close-settings"));
    await expect(page.locator(PANEL)).toBeHidden();
    expect(await takesText(page)).toBe(false);
  }
});

test("WUI-09: the sessions list holds nothing while Settings is open", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await page.locator("#settings").click();
  await tell(page, [sessions([row("beta", { title: "beta" })])]);
  await expect(page.locator("#sessions li")).toHaveCount(2);
  await expect(page.locator("#list-rows li")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.locator("#open-list").click();
  await expect(page.locator("#list-rows li")).toHaveCount(2);
});

for (const on of [true, false]) {
  test.describe(`web.notifications.enabled = ${on}`, () => {
    test.use({ settings: [`web.notifications.enabled = ${on}`] });

    test(`WUI-09: Settings says which browser this is, and what of notifications there is: ${on ? "on" : "off"} @all`, async ({ page, web, clocks, used }) => {
      await pair(page, web, clocks, used);
      await page.locator("#settings").click();
      const id = page.locator("#browser-id");
      await expect(id).toHaveText(/^[0-9a-f]{8}$/);
      // It is the one that the serving machine lists.
      await web.terminal(["web", "list"]).shows((await id.textContent()) as string);
      await expect(page.locator("#browser-address")).toHaveText(new URL(web.address).origin);
      await page.getByRole("tab", { name: "Notifications" }).click();
      // One message, and no switch that does nothing.
      await expect(page.getByRole("tabpanel", { name: "Notifications" })).toHaveText(
        on ? "Notifications cannot be turned on from this page yet." : "Notifications are off on the serving machine.",
        { useInnerText: true },
      );
      await expect(page.locator(PANEL).getByRole("switch")).toHaveCount(0);
    });
  });
}
