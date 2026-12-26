// The panels of the page, for the tests that go through all of them.
import { type Page, expect } from "@playwright/test";
import { PHONE } from "./phone";
import { resizeWindow } from "./room";

/** A panel, which is a tab of its sheet. */
export type Panel = {
  /** The name of its tab, and its title in the wide layout unless its sheet has a title. */
  name: string;
  /** The title of its sheet, if that has one. Its tabs show in both layouts then. */
  title?: string;
  /** The dialog that it is in. */
  dialog: string;
  tab: string;
  /** What it holds. */
  shows: string;
  /** Its controls after its tab, in the order in which Tab reaches them, if it has any. */
  controls?: string[];
  /** Whether its controls are there only in a browser that has passkeys, which Playwright's WebKit has not. */
  passkeys?: boolean;
};

/** The panels there are. A ticket that adds a panel or fills one changes this list. */
export const PANELS: readonly Panel[] = [
  { name: "Sessions", dialog: "#list", tab: "tab-sessions", shows: "#search" },
  { name: "Commands", dialog: "#list", tab: "tab-commands", shows: "#palette-search", controls: ["palette-search"] },
  {
    name: "Keys",
    dialog: "#list",
    tab: "tab-keys",
    shows: "#keys-search",
    controls: ["keys-search", "keys-change", "keys-remove", "keys-reset", "keys-reset-all"],
  },
  ...[
    { name: "This browser", tab: "tab-this-browser", shows: "#browser-id", controls: ["browser-rename", "browser-passkey", "browser-forget", "screen-reader", "minimum-contrast", "phone-zoom"] },
    // In a browser that has notifications. One that has none is told so in their place (notifications.spec.ts).
    { name: "Notifications", tab: "tab-notifications", shows: "#notifications-on", controls: ["notifications-on", "notifications-hide"] },
    {
      name: "Key row",
      tab: "tab-key-row",
      shows: "#editor-spare",
      // Each of the two groups of keys is one stop, and a button that can do nothing now is one too.
      controls: ["editor-row", "editor-left", "editor-right", "editor-turn", "editor-reset", "editor-spare"],
    },
    { name: "Paired browsers", tab: "tab-paired-browsers", shows: "#pair-browser", controls: ["pair-browser"] },
    // A new passkey's button is off until it has a name.
    { name: "Passkeys", tab: "tab-passkeys", shows: "#passkeys-summary", controls: ["passkey-name"], passkeys: true },
  ].map((panel) => ({ ...panel, title: "Settings", dialog: "#settings-panel" })),
];

/** The confirmation of a Delete, which lies over the panel it was asked for in, or over the session. */
export const CONFIRMATION = {
  name: "Delete session",
  dialog: "#delete-panel",
  /** Its controls, in the order in which Tab reaches them. */
  controls: ["close-delete", "delete-cancel", "delete-confirm"],
};

/** The tabs of Settings, in their order. */
export const SETTINGS = PANELS.filter(({ title }) => title === "Settings");

/**
 * Opens `panel` with the mouse and has it in a window `width` wide. Each
 * sheet is opened in the layout that has a button for it without a touch
 * screen: the sessions sheet as a phone's, and Settings from the toolbar.
 */
export async function opens(page: Page, panel: Panel, { width, height }: { width: number; height: number }): Promise<void> {
  const [from, button] = panel.title ? [{ width: 1280, height: 720 }, "#settings"] : [PHONE, "#strip-sessions"];
  await resizeWindow(page, from.width, from.height);
  await page.locator(button).click();
  await page.getByRole("tab", { name: panel.name, exact: true }).click();
  await resizeWindow(page, width, height);
  await expect(page.getByRole("dialog", { name: panel.title ?? panel.name }).locator(panel.shows)).toBeVisible();
}

/**
 * Opens the confirmation of a Delete of `session` over the sessions list, in
 * a window `width` wide: by Delete in the search field, which finds it.
 */
export async function confirms(page: Page, session: string, { width, height }: { width: number; height: number }): Promise<void> {
  await opens(page, PANELS[0], { width, height });
  await page.locator("#search").focus();
  await page.keyboard.type(session);
  await expect(page.locator('#list-rows [aria-selected="true"]')).toContainText(session);
  await page.keyboard.press("Delete");
  await expect(page.getByRole("dialog", { name: CONFIRMATION.name })).toBeVisible();
}
