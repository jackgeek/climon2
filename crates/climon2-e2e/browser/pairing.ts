// A pairing as a user makes it: `c2 web pair` in a terminal beside the
// browser, the code typed into the pairing page, and the approval in the
// terminal's dialog. Every scenario that needs a paired browser pairs it
// here.
import { type Page, expect } from "@playwright/test";
import type { Used } from "./blanket";
import type { Clocks } from "./harness";
import type { Terminal } from "./terminal";
import type { WebMonitor } from "./web-monitor";

/** How often a browser that waits for approval asks after its pairing, in ms. */
export const ASK_EVERY = 2_000;

/** The characters a pairing code is made of. */
const CODE = /^[23456789ABCDEFGHJKMNPQRSTUVWXYZ]{4} [23456789ABCDEFGHJKMNPQRSTUVWXYZ]{4}$/;

/** The row of the approval dialog's buttons and a column of Approve, counted from 0. */
const BUTTONS = 10;
const APPROVE = 8;

/**
 * The pairing code that `c2 web pair` shows in `terminal`, as it shows it:
 * two groups of four. It is recorded as used.
 */
export async function shownCode(terminal: Terminal, used: Used): Promise<string> {
  await terminal.shows("Pairing code: ");
  const screen = await terminal.shows("Waiting for the browser...");
  const code = screen.split("Pairing code: ")[1].split("\n")[0].trim();
  expect(code).toMatch(CODE);
  used.pairingCode(code);
  return code;
}

/** Types `typed` into the boxes of the pairing page, from the first, and enters it. */
export async function enterCode(page: Page, typed: string): Promise<void> {
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  await page.keyboard.type(typed);
  await page.keyboard.press("Enter");
}

/** The check number that the pairing page shows while it waits, such as `041 977`. */
export async function checkNumber(page: Page): Promise<string> {
  await expect(page.locator("#pairing-said")).toHaveText("Waiting for approval");
  const number = (await page.locator("#pairing-number").textContent()) as string;
  expect(number).toMatch(/^\d{3} \d{3}$/);
  return number;
}

/**
 * Approves the browser in the dialog of `terminal`, which shows the check
 * number `number`: under `name` when one is given, typed in place of the
 * suggested one, and by a click on Approve or by the keyboard alone.
 * Returns the name the browser was paired under.
 */
export async function approve(
  terminal: Terminal,
  number: string,
  how: "click" | "keys",
  name?: string,
): Promise<string> {
  const screen = await terminal.shows("[> Cancel <]");
  expect(screen).toContain(`Check number:    ${number}`);
  const suggested = (/Name: "(.*)"/.exec(screen) as RegExpExecArray)[1];
  await terminal.dialogReadsKeys();
  if (name !== undefined) {
    await terminal.send("\x7f".repeat(suggested.length) + name);
    await terminal.shows(`Name: "${name}"`);
  }
  if (how === "click") {
    await terminal.press(BUTTONS, APPROVE);
    await terminal.shows("[> Approve <]");
    await terminal.release(BUTTONS, APPROVE);
  } else {
    await terminal.send("\t");
    await terminal.shows("[> Approve <]");
    await terminal.send("\r");
  }
  const paired = name ?? suggested;
  await terminal.shows(`Paired "${paired}" (browser ID `);
  expect(await terminal.exit()).toBe(0);
  return paired;
}

/** Waits until `page` shows the web view of a browser that has signed in. */
export async function signedIn(page: Page): Promise<void> {
  await expect(page.locator("#terminal .xterm-screen")).toBeVisible();
  await expect(page.locator("#pairing")).toBeHidden();
  // The web monitor has told it of the user's sessions.
  await expect(page.locator("#sessions")).not.toHaveAttribute("hidden");
}

/**
 * Pairs the browser of `page` with `web` and waits until it has signed in:
 * opens the page, enters the code of a `c2 web pair`, and approves there.
 * The page is opened at `address`, one of the web monitor's: at `localhost`
 * unless a public address is given.
 */
export async function pair(
  page: Page,
  web: WebMonitor,
  clocks: Clocks,
  used: Used,
  address: string = web.address,
): Promise<void> {
  await page.goto(address);
  // A pairing for a public address is started for that address.
  const at = address === web.address ? [] : ["--address", new URL(address).origin];
  const terminal = web.terminal(["web", "pair", ...at]);
  await enterCode(page, await shownCode(terminal, used));
  await approve(terminal, await checkNumber(page), "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);
}
