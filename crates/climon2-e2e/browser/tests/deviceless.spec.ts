// A browser without a passkey device (#1363): WSIGN-10 at the Page layer.
// The other passkey scenarios are in `passkeys.spec.ts`.
//
// These have a browser process of their own. Firefox leaves its passkey
// prompt open after the page gave the request up, and lets no window of the
// process stay in full screen while the prompt is there (#2230).
import type { Page } from "@playwright/test";
import { cut, watched } from "../attempts";
import { expect, test } from "../harness";
import { settings } from "../paired";
import { pair } from "../pairing";

// An option of the browser's start that a file sets gives the file its own
// worker, and so its own browser.
test.use({ launchOptions: {} });

const NONE = "No passkeys. A passkey lets a browser that lost its pairing pair again without a code.";

declare global {
  /** The signal of each request for a new passkey that reached the browser. */
  var passkeySignals: AbortSignal[];
}

/** Records each request for a new passkey of `page`, from the next page it loads on, and passes it on to the browser. */
async function recorded(page: Page): Promise<void> {
  await page.addInitScript(() => {
    globalThis.passkeySignals = [];
    // Playwright's WebKit has no such support.
    if (typeof CredentialsContainer === "function") {
      const { create } = CredentialsContainer.prototype;
      CredentialsContainer.prototype.create = function (options) {
        globalThis.passkeySignals.push(options?.signal as AbortSignal);
        return create.call(this, options);
      };
    }
  });
}

/** Whether `page` gave each request up that reached the browser. */
const givenUp = (page: Page) => page.evaluate(() => globalThis.passkeySignals.map(({ aborted }) => aborted));

/** What the page says of what just happened. */
const said = (page: Page) => page.locator("#said");

/** Names a new passkey `name` in the tab Passkeys, which is open, and adds it. */
async function adds(page: Page, name: string): Promise<void> {
  await page.getByRole("textbox", { name: "Name" }).fill(name);
  await page.getByRole("button", { name: "Add a passkey" }).click();
}

const again = (page: Page) => page.getByRole("button", { name: "Pair again with a passkey" });

test("WSIGN-10 a browser without a passkey device says so, each in its own way @all", async ({
  page,
  context,
  web,
  clocks,
  used,
  browserName,
}) => {
  // No device of any kind: what each of Playwright's browsers does by itself.
  await watched(page);
  await recorded(page);
  await page.goto(web.address);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  // Playwright's WebKit has no passkeys at all. The page offers none.
  const able = browserName !== "webkit";
  await expect(again(page)).toBeVisible({ visible: able });
  await pair(page, web, clocks, used);
  await settings(page, "Passkeys");
  await expect(page.locator("#passkeys-summary")).toHaveText(NONE);
  await expect(page.getByText("This browser has no passkeys, so none can be added here.")).toBeVisible({
    visible: !able,
  });
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeVisible({ visible: able });
  if (browserName === "chromium") {
    // Without a device it refuses at once.
    await adds(page, "Phone");
    await expect(said(page)).toHaveText("This browser could not have a passkey made here.");
    await expect(page.getByRole("button", { name: "Add a passkey" })).toBeEnabled();
  }
  if (browserName === "firefox") {
    // It waits for a device. The page says so, and gives the wait up when the connection is lost.
    await adds(page, "Phone");
    await expect(page.locator("#passkey-waits")).toHaveText("Waiting for the passkey");
    await expect.poll(() => givenUp(page)).toEqual([false]);
    await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();
    await context.setOffline(true);
    await cut(page);
    await expect(page.locator("#lost")).toBeVisible();
    await expect(page.locator("#passkey-waits")).toHaveText("");
    expect(await givenUp(page)).toEqual([true]);
    await expect(said(page)).toHaveText("");
    await context.setOffline(false);
  }
  expect(await web.passkeys()).toEqual([]);
});
