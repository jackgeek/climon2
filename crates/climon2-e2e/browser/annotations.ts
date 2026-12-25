// The annotations drawer: its parts, and what a page asks to be saved.
import type { Page } from "@playwright/test";
import { asked } from "./fed";

export const drawer = (page: Page) => page.getByRole("region", { name: "Annotations" });
export const field = (page: Page, name: "Name" | "Note") => drawer(page).getByRole("textbox", { name, exact: true });
export const heading = (page: Page) => page.locator("#annotations-label");
export const error = (page: Page) => page.locator("#annotations-says");
export const revert = (page: Page) => drawer(page).getByRole("button", { name: "Revert" });

/** What a page that a test feeds asked to be saved, in order: each request whole, but for its type. */
export async function saves(page: Page): Promise<Record<string, unknown>[]> {
  return (await asked(page, "annotations_set")).map(({ type: _, ...save }) => save);
}

/** The edge above the drawer, as the mouse finds it. */
export async function top(page: Page): Promise<number> {
  const box = await drawer(page).boundingBox();
  return (box as NonNullable<typeof box>).y;
}

/** Has the window of `page` lose the keyboard to another one, which leaves the field in it as it is, as a browser says so. */
export function leavesWindow(page: Page): Promise<void> {
  return page.evaluate(() => {
    const field = document.activeElement as HTMLElement;
    field.dispatchEvent(new FocusEvent("blur"));
    field.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
    window.dispatchEvent(new Event("blur"));
  });
}
