// WSIGN-09 and WTOAST-03 at the Page layer (#1400): what a user of a web
// view sees when who can get in changes. Every expectation is written from
// those two rows, from resolutions #236 (item 9), #1132 (items 14, 18 and
// 20) and #1137, and from the web view protocol's `toast`.
//
// The web monitor is real, and so is each browser: a browser context of its
// own, with its own key. That an announcement goes ahead of a full queue,
// and what an expiry and the serving machine's commands announce, is held
// at the Web layer (`tests/web_announced.rs`). An added passkey is in
// `passkeys.spec.ts`, and what an announcement looks like beside the other
// toasts in `toasts.spec.ts`.
import type { Page } from "@playwright/test";
import { seen } from "../attempts";
import { expect, test } from "../harness";
import { cards, facts, settings } from "../paired";
import { ASK_EVERY, SUGGESTED, another, approve, checkNumber, enterCode, pair, shownCode, signedIn } from "../pairing";

/** How long a toast shows, in ms. */
const SHOWN = 3000;

/** A name that a browser's user chose, which holds what markup would. */
const NAME = "<i>Laptop</i>";

const box = (page: Page) => page.locator("#toast");
const words = (page: Page) => page.locator("#toast-rest");

/** `view` shows an announcement that says `text`, and nothing but text. */
async function announces(view: Page, text: string): Promise<void> {
  await expect(box(view)).toBeVisible();
  await expect(box(view)).toHaveAttribute("data-kind", "announcement");
  await expect(words(view)).toHaveText(text);
  // It interrupts a screen reader with the same words.
  await expect(view.locator("#toast-alert")).toHaveText(text);
  await expect(box(view).locator("i")).toHaveCount(0);
}

/** `view` is hidden, as a tab is that its user left for another. */
function hides(view: Page): Promise<void> {
  return view.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
}

test("WSIGN-09: a pairing is announced in every web view by name, browser ID, address and method, and a dismissal takes it from no web view that has yet to show it @all", async ({
  page,
  context,
  browser,
  web,
  clocks,
  used,
}) => {
  const { origin } = new URL(web.address);
  await pair(page, web, clocks, used);
  const other = await context.newPage();
  await clocks.joins(other);
  await other.goto(web.address);
  await signedIn(other);
  // Its own pairing was announced to nobody, and nothing of it is kept.
  await clocks.advance(SHOWN);
  for (const view of [page, other]) {
    await expect(box(view)).toBeHidden();
  }
  // The second web view is in a tab that its user cannot see now.
  await hides(other);

  // Another browser is paired, under a name that its user chose.
  const laptop = await another(browser, clocks);
  await laptop.goto(web.address);
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(laptop, await shownCode(terminal, used));
  await approve(terminal, await checkNumber(laptop), "keys", NAME);
  await expect(words(page)).toHaveText(/^Paired /);
  const text = (await words(page).textContent()) as string;
  const id = (/^Paired "<i>Laptop<\/i>" \(([0-9a-f]{8})\) /.exec(text) as RegExpExecArray)[1];
  expect(text).toBe(`Paired "${NAME}" (${id}) at ${origin}, with a pairing code`);
  await announces(page, text);
  await expect(box(other)).toBeHidden();
  // The serving machine printed the same words.
  expect(web.printed()).toContain(`paired "${NAME}" (${id}) at ${origin}, with a pairing code`);

  // Dismissed in the web view that showed it, it is still to come in the one that has not.
  await page.locator("#toast-dismiss").click();
  await expect(box(page)).toBeHidden();
  await clocks.advance(2 * SHOWN);
  await seen(other);
  await announces(other, text);
  await expect(box(page)).toBeHidden();
  // The new browser signs in: it is the one that was named, and is shown nothing of it.
  await clocks.advance(ASK_EVERY);
  await signedIn(laptop);
  await expect(box(laptop)).toBeHidden();
  await settings(laptop, "This browser");
  await expect(laptop.locator("#browser-id")).toHaveText(id);
  // It goes when its three seconds are over, counted from when it was shown.
  await announces(other, text);
  await clocks.advance(SHOWN - ASK_EVERY);
  await expect(box(other)).toBeHidden();
  await laptop.context().close();
});

test("WTOAST-03: a revocation in a web view is announced in the web views that stay, with who was revoked and in which browser @all", async ({
  page,
  browser,
  web,
  clocks,
  used,
  browserName,
}) => {
  const { origin } = new URL(web.address);
  const name = SUGGESTED[browserName];
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  // The pairing's announcement is dismissed: the next one is not kept waiting behind it.
  await expect(words(page)).toHaveText(/^Paired /);
  await page.locator("#toast-dismiss").click();
  await expect(box(page)).toBeHidden();

  await settings(page, "Paired browsers");
  const [own, theirs] = [cards(page, name).first(), cards(page, name).last()];
  await own.locator(".card").click();
  await theirs.locator(".card").click();
  const [mine, gone] = [(await facts(own))["Browser ID"], (await facts(theirs))["Browser ID"]];
  expect(mine).not.toBe(gone);
  await theirs.getByRole("button", { name: "Revoke" }).click();
  await expect(page.locator("#browsers > li")).toHaveCount(1);
  const text = `Revoked "${name}" (${gone}) at ${origin}, in "${name}" (${mine})`;
  await announces(page, text);
  expect(web.printed()).toContain(`revoked "${name}" (${gone}) at ${origin}, in "${name}" (${mine})`);
  // The browser that was revoked holds only the pairing page, and is told nothing of who did it.
  await expect(other.locator("#pairing-said")).toHaveText(
    "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.",
  );
  await expect(box(other)).toBeHidden();
  await expect(other.locator("body")).not.toContainText(mine);
  // It goes when its three seconds are over.
  await clocks.advance(SHOWN);
  await expect(box(page)).toBeHidden();
  await other.context().close();
});
