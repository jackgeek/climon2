// The composer as a user has it: its parts, and the ways to it.
import { type Locator, type Page, expect } from "@playwright/test";

/** What the composer says where a lost connection keeps Insert disabled (the prototype of resolution #1139). */
export const NOT_CONNECTED = "Not connected. The text is kept; Insert works again once connected.";
/** What it says where the session is not this page's to type into. */
export const NOT_DRIVEN = "This page cannot type into the session now. The text is kept; Insert works again once it can.";

/** The composer of `page`, if it is open. */
export const composer = (page: Page): Locator => page.getByRole("dialog", { name: "Compose" });
/** The field that it is written in. */
export const field = (page: Page): Locator => composer(page).getByRole("textbox", { name: "Text to insert" });
/** Its button `name`. */
export const press = (page: Page, name: "Back" | "Forward" | "Cancel" | "Insert" | "Close"): Locator =>
  composer(page).getByRole("button", { name, exact: true });

/** Opens the composer of `page` from the toolbar. Its field has the keyboard then. */
export async function composes(page: Page): Promise<void> {
  await page.locator("#toolbar").getByRole("button", { name: "Compose" }).click();
  await expect(field(page)).toBeFocused();
}
