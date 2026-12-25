// Passkeys in a browser (#1363, #1400): WSIGN-10 at the Page layer, and the
// passkeys' part of WREV-05. A paired browser adds a passkey from Settings,
// sees it listed and removes it there, and a browser whose key is gone
// pairs again with it from the pairing page. Each expectation is written
// from those rows, from resolution #236 (items 3 and 10), resolution #1143
// (item 9) and the web view protocol's Adding a passkey and Pairing with a
// passkey.
//
// The web monitor is real. No device is: `passkey-device.ts` says what each
// of the two stands for. The scenarios named "Chromium's simulated device"
// run through the browser's own passkey support, in Chromium alone. Those
// tagged `@all` put the test's stand-in in its place, and show the page and
// the web monitor in all three browsers, and nothing of Firefox's or
// WebKit's own passkey support.
//
// What the web monitor accepts and refuses of a passkey is held at the Web
// layer (`tests/web_passkeys.rs`, `tests/web_passkey_pairing.rs`).
import type { Page } from "@playwright/test";
import { cut, watched } from "../attempts";
import { expect, test } from "../harness";
import { settings } from "../paired";
import { SUGGESTED, keptRecords, pair, signedIn } from "../pairing";
import { PHONE } from "../phone";
import { StandIn, Virtual } from "../passkey-device";

/** A passkey ID: the first 8 hexadecimal digits of a hash of its key. */
const ID = /^[0-9a-f]{8}$/;

const NONE = "No passkeys. A passkey lets a browser that lost its pairing pair again without a code.";
const UNMADE = "No passkey was added: the device made none, or the browser did not allow it.";
const UNUSED = "No passkey was used, and this browser was not paired. Try again, or type a pairing code.";
const UNACCEPTED =
  "That passkey was not accepted, and this browser was not paired. A passkey pairs a browser only at the address it was added at, and only until it is removed.";

/** What the page says of what just happened. */
const said = (page: Page) => page.locator("#said");

/** The lines of the passkeys, in the list's order. */
const lines = (page: Page) => page.locator("#passkeys > li");

/** What each line says: the passkey's name, its passkey ID and when it was added. */
function listed(page: Page): Promise<string[][]> {
  return lines(page).evaluateAll((lines) =>
    lines.map((line) => [...line.children].slice(0, 3).map((part) => part.textContent ?? "")),
  );
}

/** Names a new passkey `name` in the tab Passkeys, which is open, and adds it. */
async function adds(page: Page, name: string): Promise<void> {
  await page.getByRole("textbox", { name: "Name" }).fill(name);
  await page.getByRole("button", { name: "Add a passkey" }).click();
}

/**
 * The browser of `page` loses its key, as a browser may that deletes a
 * site's data by itself, and opens the page anew: it is shown the pairing
 * page, as one that was never paired.
 */
async function losesKey(page: Page): Promise<void> {
  await page.evaluate(async () => {
    for (const { name } of await indexedDB.databases()) {
      await new Promise((resolve, reject) => {
        const deleted = indexedDB.deleteDatabase(name as string);
        deleted.onsuccess = resolve;
        deleted.onerror = reject;
      });
    }
  });
  await page.reload();
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText("");
  expect(await keptRecords(page)).toBe(0);
}

/** Every request that `page` makes of the web monitor's pairing paths from now on, by its path. */
function pairings(page: Page): string[] {
  const paths: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (request.method() === "POST") {
      paths.push(pathname);
    }
  });
  return paths;
}

const again = (page: Page) => page.getByRole("button", { name: "Pair again with a passkey" });

test("WSIGN-10 a paired browser adds a passkey with Chromium's simulated device, and pairs again with it once its key is gone", async ({
  page,
  web,
  clocks,
  used,
}) => {
  const device = await Virtual.on(page, used, true);
  const { origin } = new URL(web.address);
  await pair(page, web, clocks, used);
  const [first] = await web.paired();
  await settings(page, "Passkeys");
  await expect(page.locator("#passkeys-summary")).toHaveText(NONE);
  await expect(lines(page)).toHaveCount(0);
  // Nothing is added without a name.
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();

  await adds(page, "Phone's key");
  await expect(said(page)).toHaveText("The passkey Phone's key was added.");
  await expect(lines(page)).toHaveCount(1);
  await expect(page.locator("#passkeys-summary")).toHaveText("1 passkey");
  const [[name, id, added]] = await listed(page);
  expect(name).toBe("Phone's key");
  expect(id).toMatch(ID);
  expect(added).toMatch(/^Added \d{4}-\d\d-\d\d \d\d:\d\d$/);
  expect(await device.holds()).toBe(1);
  // It is announced, in this web view too.
  await expect(page.locator("#toast")).toHaveAttribute("data-kind", "announcement");
  await expect(page.locator("#toast-rest")).toContainText(`Passkey added: "Phone's key" (${id}) for ${origin}, in "${SUGGESTED.chromium}" (`);

  // The web monitor stores the public part alone, for the address the browser was paired at.
  const [kept, ...others] = await web.passkeys();
  expect(others).toEqual([]);
  expect(Object.keys(kept).sort()).toEqual(["added", "address", "credential", "key", "name"]);
  expect(kept.name).toBe("Phone's key");
  expect(kept.address).toBe(origin);
  // Its public key is a point of the curve, uncompressed, as text.
  expect(Buffer.from(kept.key as string, "base64url").length).toBe(65);
  // It is recorded once, with the browser that added it.
  const records = (await web.log()).split("\n").filter((line) => line.includes("passkey added"));
  expect(records.length).toBe(1);
  expect(records[0]).toContain(`passkey="Phone's key" id="${id}" by="${SUGGESTED.chromium}"`);

  // The name was used, and none is left for a next passkey.
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("");
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();
  // The device holds one for this web monitor, and makes no second.
  await adds(page, "Second");
  await expect(said(page)).toHaveText("That device holds a passkey of this web monitor already.");
  await expect(lines(page)).toHaveCount(1);
  expect(await device.holds()).toBe(1);

  // The key is gone. With the passkey the browser is paired again: it enters
  // no code, is shown no check number, and nobody approves it.
  await losesKey(page);
  const paths = pairings(page);
  await expect(again(page)).toBeVisible();
  await again(page).click();
  await signedIn(page);
  expect(paths).toEqual(["/passkey/challenge", "/passkey"]);
  expect(await keptRecords(page)).toBe(1);

  // It is a new paired browser, beside the one whose key is gone.
  const all = await web.paired();
  expect(all.length).toBe(2);
  expect(all[0]).toEqual(first);
  expect(all[1].key).not.toBe(first.key);
  expect(all[1].name).toBe(SUGGESTED.chromium);
  expect(all[1].address).toBe(origin);
  // The serving machine printed it, with the passkey that was used.
  expect(web.printed()).toContain(`with the passkey "Phone's key" (${id})`);
  await settings(page, "Paired browsers");
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 1 connected");
  await page.getByRole("tab", { name: "Passkeys", exact: true }).click();
  expect(await listed(page)).toEqual([[name, id, added]]);
});

test("WSIGN-10 Chromium's simulated device that does not verify its user adds no passkey and pairs nobody", async ({
  page,
  web,
  clocks,
  used,
}) => {
  const device = await Virtual.on(page, used, false);
  await pair(page, web, clocks, used);
  await settings(page, "Passkeys");
  await adds(page, "Phone");
  // The page asks that the user is verified, so the browser returns no passkey.
  await expect(said(page)).toHaveText(UNMADE);
  await expect(lines(page)).toHaveCount(0);
  expect(await web.passkeys()).toEqual([]);
  expect(await device.holds()).toBe(0);
  // The name stays, and the same press adds it once the device does verify.
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("Phone");
  await device.verifies(true);
  await page.getByRole("button", { name: "Add a passkey" }).click();
  await expect(said(page)).toHaveText("The passkey Phone was added.");
  await expect(lines(page)).toHaveCount(1);

  // Nor is a passkey used whose device does not verify its user.
  await device.verifies(false);
  await losesKey(page);
  const paths = pairings(page);
  await again(page).click();
  await expect(page.locator("#pairing-said")).toHaveText(UNUSED);
  // The web monitor was asked for a challenge, and was returned none.
  expect(paths).toEqual(["/passkey/challenge"]);
  expect((await web.paired()).length).toBe(1);
  expect(await keptRecords(page)).toBe(0);
  // A code can be typed again.
  await expect(page.locator("#pairing .box").first()).toBeFocused();
});

test("WSIGN-10 the page asks a device for a passkey of its own address with its user verified, and the web monitor pairs the browser again by it @all", async ({
  page,
  web,
  clocks,
  used,
  browserName,
}) => {
  const device = await StandIn.on(page, used, true);
  await pair(page, web, clocks, used);
  const [first] = await web.paired();
  await settings(page, "Passkeys");
  await expect(page.locator("#passkeys-summary")).toHaveText(NONE);
  // By the keyboard alone: the name, and Enter in it.
  await page.getByRole("textbox", { name: "Name" }).focus();
  await page.keyboard.type("Phone");
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText("The passkey Phone was added.");
  await expect(page.locator("#passkeys-summary")).toHaveText("1 passkey");
  const [[name, id]] = await listed(page);
  expect([name, id]).toEqual(["Phone", expect.stringMatching(ID)]);
  // It is announced in the web views, this one too: the passkey, the address
  // it is for and the paired browser that added it.
  const { origin } = new URL(web.address);
  const announced = new RegExp(`^Passkey added: "Phone" \\(${id}\\) for ${origin}, in "${SUGGESTED[browserName]}" \\([0-9a-f]{8}\\)$`);
  await expect(page.locator("#toast")).toHaveAttribute("data-kind", "announcement");
  await expect(page.locator("#toast-rest")).toHaveText(announced);
  expect(web.printed()).toContain(`passkey added: "Phone" (${id}) for ${origin}, in "${SUGGESTED[browserName]}" (`);
  // What the page asked the device for.
  expect(device.asked).toEqual([
    {
      kind: "create",
      rp: "localhost",
      verification: "required",
      algorithms: [-7],
      resident: "required",
      attestation: "none",
      named: 0,
    },
  ]);
  const [kept] = await web.passkeys();
  expect(Object.keys(kept).sort()).toEqual(["added", "address", "credential", "key", "name"]);

  // The name was used, and none is left for a next passkey.
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("");
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();
  // A second one names the first, so that a device which holds it makes no other.
  await adds(page, "Second");
  await expect(said(page)).toHaveText("That device holds a passkey of this web monitor already.");
  expect(device.asked[1].named).toBe(1);
  expect(device.holds).toBe(1);
  await expect(lines(page)).toHaveCount(1);

  await losesKey(page);
  const paths = pairings(page);
  // By the keyboard alone.
  await again(page).focus();
  await page.keyboard.press("Enter");
  await signedIn(page);
  expect(paths).toEqual(["/passkey/challenge", "/passkey"]);
  // It named no passkey: the device offers what it holds for this address.
  expect(device.asked[2]).toEqual({
    kind: "get",
    rp: "localhost",
    verification: "required",
    algorithms: null,
    resident: null,
    attestation: null,
    named: 0,
  });
  const all = await web.paired();
  expect(all.length).toBe(2);
  expect(all[0]).toEqual(first);
  expect(all[1].key).not.toBe(first.key);
  expect(all[1].name).toBe(SUGGESTED[browserName]);
  expect(await keptRecords(page)).toBe(1);
});

test("WSIGN-10 a passkey whose device says that it did not verify its user is refused by the web monitor, to add and to pair @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  // A device that returns a passkey all the same, as no browser should let one.
  const device = await StandIn.on(page, used, false);
  await pair(page, web, clocks, used);
  await settings(page, "Passkeys");
  await adds(page, "Phone");
  await expect(said(page)).toHaveText(
    "The web monitor did not take that passkey. If your device kept it, remove it there.",
  );
  await expect(lines(page)).toHaveCount(0);
  expect(await web.passkeys()).toEqual([]);

  // One that verified is added, and is then used without the user verified.
  device.verifies = true;
  await adds(page, "Tablet");
  await expect(said(page)).toHaveText("The passkey Tablet was added.");
  device.verifies = false;
  await losesKey(page);
  const paths = pairings(page);
  await again(page).click();
  await expect(page.locator("#pairing-said")).toHaveText(UNACCEPTED);
  expect(paths).toEqual(["/passkey/challenge", "/passkey"]);
  expect((await web.paired()).length).toBe(1);
  expect(await keptRecords(page)).toBe(0);
  // And is accepted once it is.
  device.verifies = true;
  await again(page).click();
  await signedIn(page);
  expect((await web.paired()).length).toBe(2);
});

test("WREV-05 the passkeys are listed beside the paired browsers and removed there, and a removed one pairs nobody @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  const device = await StandIn.on(page, used, true);
  await pair(page, web, clocks, used);
  await settings(page, "Passkeys");
  await adds(page, "Phone");
  await expect(lines(page)).toHaveCount(1);
  // Removed on the serving machine, the list follows.
  const [[, id]] = await listed(page);
  const revoke = web.terminal(["web", "revoke", id]);
  expect(await revoke.exit()).toBe(0);
  await expect(lines(page)).toHaveCount(0);
  await expect(page.locator("#passkeys-summary")).toHaveText(NONE);

  // The web monitor names it to no device any more, so the device makes another.
  await adds(page, "Phone");
  await expect(said(page)).toHaveText("The passkey Phone was added.");
  await expect(lines(page)).toHaveCount(1);
  expect(device.holds).toBe(2);

  // Removed in the web view, by the keyboard alone, with nothing asked first.
  const remove = page.getByRole("button", { name: "Remove the passkey Phone" });
  await remove.focus();
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText("The passkey Phone was removed.");
  await expect(lines(page)).toHaveCount(0);
  expect(await web.passkeys()).toEqual([]);
  // The keyboard stays in the panel.
  await expect(page.getByRole("tab", { name: "Passkeys", exact: true })).toBeFocused();
  // No web view is closed by it.
  await expect(page.locator("#lost")).toBeHidden();

  // The device still offers it, and the web monitor takes it no longer.
  await losesKey(page);
  await again(page).click();
  await expect(page.locator("#pairing-said")).toHaveText(UNACCEPTED);
  expect((await web.paired()).length).toBe(1);
});

test("WSIGN-10 Add a passkey in This browser leads to the tab Passkeys, in both layouts @all", async ({ page, web, clocks, used }) => {
  await StandIn.on(page, used, true);
  await pair(page, web, clocks, used);
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  // Settings stays open when the layout changes.
  for (const size of [{ width: 1280, height: 720 }, PHONE]) {
    await page.setViewportSize(size);
    await page.getByRole("tab", { name: "This browser", exact: true }).click();
    await page.getByRole("tabpanel", { name: "This browser" }).getByRole("button", { name: "Add a passkey" }).click();
    await expect(page.getByRole("tabpanel", { name: "Passkeys" })).toBeVisible();
    await expect(page.getByRole("textbox", { name: "Name" })).toBeFocused();
    // WebKit lays the strip out a fraction of a pixel wider than the screen.
    await expect(page.getByRole("tab", { name: "Passkeys", exact: true })).toBeInViewport({ ratio: 0.99 });
  }
  // And so does the button on this browser's card.
  await page.getByRole("tab", { name: "Paired browsers", exact: true }).click();
  await page.locator("#browsers .card").click();
  await page.locator("#browsers").getByRole("button", { name: "Add a passkey" }).click();
  await expect(page.getByRole("textbox", { name: "Name" })).toBeFocused();
});

test("WSIGN-10 nothing of a passkey is asked while the connection is lost @all", async ({ page, context, web, clocks, used }) => {
  const device = await StandIn.on(page, used, true);
  await watched(page);
  await pair(page, web, clocks, used);
  await settings(page, "Passkeys");
  await adds(page, "Phone");
  await expect(lines(page)).toHaveCount(1);
  await page.getByRole("textbox", { name: "Name" }).fill("Tablet");
  await context.setOffline(true);
  await cut(page);
  await expect(page.locator("#lost")).toBeVisible();
  // The list is the last that was told.
  await expect(lines(page)).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Remove the passkey Phone" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();
  await expect(page.getByRole("textbox", { name: "Name" })).toBeDisabled();
  expect(device.asked.length).toBe(1);
  // Connected again, the name that was typed is there, and can be added.
  await context.setOffline(false);
  await expect(page.locator("#lost")).toBeHidden();
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("Tablet");
  await expect(page.getByRole("button", { name: "Add a passkey" })).toBeEnabled();
  await expect(page.getByRole("button", { name: "Remove the passkey Phone" })).toBeEnabled();
});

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
    await expect(page.getByRole("button", { name: "Add a passkey" })).toBeDisabled();
    await context.setOffline(true);
    await cut(page);
    await expect(page.locator("#lost")).toBeVisible();
    await expect(page.locator("#passkey-waits")).toHaveText("");
    await expect(said(page)).toHaveText("");
    await context.setOffline(false);
  }
  expect(await web.passkeys()).toEqual([]);
});
