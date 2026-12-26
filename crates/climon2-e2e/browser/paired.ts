// The paired browsers in Settings, and a pairing that a web view starts
// there: what a user does with them, for the scenarios that have two or
// three browsers at one web monitor.
import { type Locator, type Page, expect } from "@playwright/test";
import type { Used } from "./blanket";
import type { Clocks } from "./harness";
import { CODE } from "./pairing";

/** The most that both clocks move at once while a web view is connected, in ms: less than a heartbeat apart. */
const STEP = 4_000;

/**
 * Lets `millis` pass on both clocks, a few seconds at a time, so that each
 * connected page and the web monitor go on hearing of each other.
 */
export async function passes(clocks: Clocks, millis: number): Promise<void> {
  for (let left = millis; left > 0; left -= STEP) {
    await clocks.advance(Math.min(left, STEP));
  }
}

/** Opens Settings at its tab `name`, from the toolbar of the wide layout. */
export async function settings(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByRole("tab", { name, exact: true }).click();
  await expect(page.getByRole("tabpanel", { name, exact: true })).toBeVisible();
}

/** The cards of the paired browsers that are named `name`. Two browsers may share a name. */
export function cards(page: Page, name: string): Locator {
  return page.locator("#browsers > li").filter({ has: page.locator(".name").getByText(name, { exact: true }) });
}

/** What an open card says of its browser, each fact by its name. */
export async function facts(card: Locator): Promise<Record<string, string>> {
  const names = await card.locator("dt").allTextContents();
  const values = await card.locator("dd").allTextContents();
  return Object.fromEntries(names.map((name, at) => [name, values[at]]));
}

/** The dialog of a pairing that the browser of `page` started. */
export function dialog(page: Page): Locator {
  return page.getByRole("dialog", { name: "Pair a browser" });
}

/**
 * Starts a pairing in the web view `page`, whose Settings show the paired
 * browsers, and returns the pairing code as its dialog shows it: two groups
 * of four. It is recorded as used.
 */
export async function starts(page: Page, used: Used): Promise<string> {
  await page.getByRole("button", { name: "Pair a browser", exact: true }).click();
  await expect(dialog(page)).toBeVisible();
  await expect(dialog(page).locator("#pair-code")).toHaveText(CODE);
  const code = (await dialog(page).locator("#pair-code").textContent()) as string;
  used.pairingCode(code);
  return code;
}

/** The local day and time of `seconds` since the Unix epoch, as a card writes it. */
export function when(seconds: number): string {
  const at = new Date(seconds * 1000);
  const two = (part: number) => `${part}`.padStart(2, "0");
  const day = [at.getFullYear(), two(at.getMonth() + 1), two(at.getDate())].join("-");
  return `${day} ${two(at.getHours())}:${two(at.getMinutes())}`;
}
