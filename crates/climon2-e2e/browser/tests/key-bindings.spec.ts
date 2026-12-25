// WKEY-03, WKEY-04 and the bound key of WKEY-02 at the Page layer (#1395):
// the key bindings screen. Every expectation is written from those rows of
// the acceptance document, from resolutions #1137 and #1136, and from the
// terminal monitor's screen (docs/tui/keyboard.md, "Key bindings screen").
//
// The web monitor is a real one wherever a key is judged or saved. The page
// is fed where the test must choose what it is told and when.
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Browser, Page } from "@playwright/test";
import { BINDINGS, PREFERENCES, SETUP, asked, fed, row, sessions, tell } from "../fed";
import { type Clocks, expect, test } from "../harness";
import { another, pair, signedIn } from "../pairing";
import { KEYBOARD, PHONE, device, onScreenKeyboard } from "../phone";
import { resizeWindow } from "../room";
import type { WebMonitor } from "../web-monitor";

/** How long a toast shows, in ms. */
const TOAST = 3_000;

const LIVE = [
  PREFERENCES,
  sessions([row("alpha", { title: "alpha" })]),
  { type: "selection", session: "alpha", view: "live", control: "controlling", message: null, older_omitted: false },
];

const field = (page: Page) => page.getByRole("combobox", { name: "Search commands" });
const said = (page: Page) => page.locator("#keys-said");
const details = (page: Page) => page.locator("#keys-details");
const highlighted = (page: Page) => page.locator('#keys-rows [aria-selected="true"] .name');
const confirmation = (page: Page, name: string) => page.getByRole("dialog", { name, exact: true });
const button = (page: Page, name: string) => page.locator("#keys-acts").getByRole("button", { name, exact: true });

/** What the row of the command `id` shows: its keys in both modes, and where they come from. */
const columns = (page: Page, id: string) =>
  page.locator(`[id="binding-${id}"]`).evaluate((item) => [...item.children].slice(1).map((part) => part.textContent));

/** Opens the screen from the toolbar. */
async function opens(page: Page): Promise<void> {
  await page.locator("#keys").click();
  await expect(field(page)).toBeFocused();
}

/** Finds the command `name`, which is then highlighted. */
async function finds(page: Page, name: string): Promise<void> {
  await field(page).fill(name);
  await expect(highlighted(page)).toHaveText(name);
}

/** Has a key captured for the command `name`, and presses `key`. */
async function captures(page: Page, name: string, key: string): Promise<void> {
  await finds(page, name);
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText(`Press a key for ${name}; Escape cancels`);
  await page.keyboard.press(key);
}

/** Has `page`, which has loaded nothing yet, be on no Mac: there a browser has no functions on Ctrl to give up. */
async function elsewhere(page: Page): Promise<void> {
  await page.addInitScript(() => Object.defineProperty(navigator, "platform", { get: () => "Linux x86_64" }));
}

/** Two web views of two paired browsers, with no toast in either. */
async function two(page: Page, browser: Browser, web: WebMonitor, clocks: Clocks, used: Parameters<typeof pair>[3]): Promise<Page> {
  await elsewhere(page);
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await elsewhere(other);
  await pair(other, web, clocks, used);
  // The first page announces the other browser, and no longer.
  await expect(page.locator("#toast")).toBeVisible();
  await clocks.advance(TOAST);
  await expect(page.locator("#toast")).toBeHidden();
  return other;
}

const saved = (web: WebMonitor) => readFile(join(web.home, "keybindings.toml"), "utf8");

test("WKEY-03: a change to the keys is every web view's at once, and the file's @all", async ({ page, browser, web, clocks, used }, info) => {
  const other = await two(page, browser, web, clocks, used);
  for (const view of [page, other]) {
    await opens(view);
  }
  const both = async (id: string, expected: string[]) => {
    for (const view of [page, other]) {
      await expect.poll(() => columns(view, id)).toEqual(expected);
    }
  };
  await captures(page, "Exit the monitor", "q");
  await expect(said(page)).toHaveText("Q is bound to Exit the monitor");
  await expect(field(page)).toBeFocused();
  await both("exit", ["Ctrl+5 then X, Ctrl+5 then Q", "Ctrl+5 then X, Ctrl+5 then Q", "saved"]);
  await expect.poll(() => saved(web)).toContain('exit = ["X", "Q"]');

  // A key that another command has asks first, and Cancel has the keyboard.
  await captures(page, "Exit the monitor", "Control+k");
  const replace = confirmation(page, "Replace key");
  await expect(replace).toContainText(
    "Ctrl+K is bound to Delete session. Replace it? Delete session will lose this key. It will then be reachable only from the command palette.",
  );
  await expect(replace.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.screenshot({ path: info.outputPath("replace.png") });
  await page.keyboard.press("Enter");
  await expect(replace).toBeHidden();
  await expect(field(page)).toBeFocused();
  expect(await columns(page, "exit")).toEqual(["Ctrl+5 then X, Ctrl+5 then Q", "Ctrl+5 then X, Ctrl+5 then Q", "saved"]);
  await captures(page, "Exit the monitor", "Control+k");
  await expect(replace.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(replace.getByRole("button", { name: "Replace" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(replace).toBeHidden();
  await both("exit", ["Ctrl+5 then X, Ctrl+K*", "Ctrl+5 then X, Ctrl+5 then Ctrl+K*", "saved"]);
  await field(page).fill("");
  await both("session.delete", ["", "", "default"]);

  // Remove takes the last key, and Reset gives the defaults back.
  await finds(page, "Exit the monitor");
  await page.keyboard.press("Delete");
  await both("exit", ["Ctrl+5 then X", "Ctrl+5 then X", "saved"]);
  await button(page, "Reset").click();
  await both("exit", ["Ctrl+5 then X", "Ctrl+5 then X", "default"]);
  await expect.poll(() => saved(web)).not.toContain("exit");

  // Reset all says whose keys it changes. The other web view may ask for it.
  await captures(page, "Exit the monitor", "q");
  await expect(said(page)).toHaveText("Q is bound to Exit the monitor");
  await button(other, "Reset all").click();
  const all = confirmation(other, "Reset all");
  await expect(all).toContainText("This changes the keys of every web view at once, and of every TUI when it next starts.");
  await expect(all.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Escape");
  await other.keyboard.press("Escape");
  await expect(all).toBeHidden();
  await expect.poll(() => columns(other, "exit")).toEqual(["Ctrl+5 then X, Ctrl+5 then Q", "Ctrl+5 then X, Ctrl+5 then Q", "saved"]);
  await button(other, "Reset all").click();
  await all.getByRole("button", { name: "Reset all" }).click();
  await expect(all).toBeHidden();
  await expect.poll(() => columns(other, "exit")).toEqual(["Ctrl+5 then X", "Ctrl+5 then X", "default"]);
  await expect.poll(() => saved(web)).not.toContain("exit");
  for (const view of [page, other]) {
    await expect(view.locator("#toast")).toBeHidden();
  }
  await other.context().close();
});

test("WKEY-03: a key that no command may have is refused with the TUI's reason, and the next one is captured @all", async ({ page, web, clocks, used }) => {
  await pair(page, web, clocks, used);
  await opens(page);
  await finds(page, "Exit the monitor");
  await button(page, "Change").click();
  await expect(said(page)).toHaveText("Press a key for Exit the monitor; Escape cancels");
  for (const [key, why] of [
    ["Tab", "Tab moves between areas"],
    ["Shift+Tab", "Shift+Tab moves between areas"],
    ["F5", "The monitor cannot bind this key"],
    ["Shift+Home", "The monitor cannot bind this key"],
    ["Control+5", "This is the prefix"],
    ["Control+i", "Ctrl+I is Tab"],
    ["Enter", "The monitor cannot bind this key"],
  ]) {
    await page.keyboard.press(key);
    await expect(said(page), key).toHaveText(`${why}; press another key`);
  }
  await page.keyboard.press("Escape");
  await expect(said(page)).toHaveText("");
  await expect(field(page)).toBeFocused();
  expect(await columns(page, "exit")).toEqual(["Ctrl+5 then X", "Ctrl+5 then X", "default"]);
  // Two commands have keys that are not changed here.
  for (const [name, why] of [
    ["Take control", "Set client.take_control_key instead"],
    ["Focus next area", "Its key is fixed"],
  ]) {
    await finds(page, name);
    await expect(details(page)).toHaveText(why);
    await page.keyboard.press("Enter");
    await expect(said(page)).toHaveText(why);
    await expect(field(page)).toBeEnabled();
  }
  await page.keyboard.press("Escape");
  await expect(field(page)).toBeHidden();
});

test("WKEY-02: a bound key that the browser uses too runs its command alone, and the screen names both @all", async ({ page, web, clocks, used }, info) => {
  await elsewhere(page);
  await pair(page, web, clocks, used);
  await page.keyboard.press("Control+b");
  await expect(field(page)).toBeFocused();
  await captures(page, "Command palette", "Control+a");
  await expect(said(page)).toHaveText("Ctrl+A is bound to Command palette. Replaces the browser's Select all");
  await expect(details(page)).toHaveText("Ctrl+P: Replaces the browser's Print; Ctrl+A: Replaces the browser's Select all");
  await expect(page.locator("#keys-kept")).toContainText("Ctrl+N, Ctrl+T and Ctrl+W");
  await expect(page.locator("#keys-prefix")).toHaveText("Browser keys. Prefix: Ctrl+5 (replaces the browser's Go to tab 5)");
  // One that the browser keeps can be bound, and is said not to arrive.
  await captures(page, "Next session", "Control+PageUp");
  await expect(said(page)).toHaveText("Ctrl+PageUp is bound to Next session. This key may not reach the web monitor");
  await page.screenshot({ path: info.outputPath("keys.png") });
  await page.keyboard.press("Escape");
  await expect(field(page)).toBeHidden();
  await page.evaluate(() => {
    globalThis.pressed = [];
    addEventListener("keydown", (event) => pressed.push(event), { capture: true });
  });
  await page.keyboard.press("Control+a");
  await expect(page.getByRole("combobox", { name: "Type a command" })).toBeFocused();
  expect(await page.evaluate(() => pressed.filter(({ key }) => key === "a").map((event) => event.defaultPrevented))).toEqual([true]);
});

test("WKEY-04: a damaged entry is ignored and marked, and a key that cannot be saved works until the web monitor restarts @all", async ({ page, browser, web, clocks, used }, info) => {
  const file = join(web.home, "keybindings.toml");
  await web.pause();
  await writeFile(file, 'version = 1\n[bindings]\nexit = "Hyper+X"\n');
  await web.resume();
  const other = await two(page, browser, web, clocks, used);
  const notice = 'Saved key bindings: exit: invalid key string "Hyper+X"; using defaults for exit';
  await expect.poll(() => web.printed().split(notice).length).toBe(2);
  await opens(page);
  await expect(page.locator("#toast")).toBeHidden();
  await expect(page.locator("#keys-notice")).toHaveText(notice);
  await finds(page, "Exit the monitor");
  expect(await columns(page, "exit")).toEqual(["Ctrl+5 then X", "Ctrl+5 then X", "default (saved keys ignored)"]);
  await expect(details(page)).toHaveText("Its saved keys cannot be used and are ignored");
  // The notice takes its room from the list, and all of the screen is there.
  await expect(page.locator("#keys-kept")).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: info.outputPath("damaged.png") });

  await rm(file);
  await mkdir(file);
  await captures(page, "Command palette", "Control+a");
  await expect(said(page)).toHaveText(/^Could not save key bindings: .+\. The change holds until the web monitor restarts\.$/);
  await expect(page.locator("#toast")).toBeHidden();
  // It works in the other web view, which is told of no trouble.
  await other.keyboard.press("Control+a");
  await expect(other.getByRole("combobox", { name: "Type a command" })).toBeFocused();
  await expect(other.locator("#toast")).toBeHidden();
  await web.pause();
  await rm(file, { recursive: true });
  await web.resume();
  await page.reload();
  await signedIn(page);
  await opens(page);
  await finds(page, "Command palette");
  await expect.poll(async () => (await columns(page, "palette"))[2]).toBe("default");
  await expect(page.locator("#keys-notice")).toBeHidden();
  await other.context().close();
});

test("WKEY-03: the search filters as the palette does, within the groups @all", async ({ page, web }) => {
  const group = (id: string) => (/^(palette|mode|keys)/.test(id) ? "Monitor" : id.startsWith("sessions.") ? "Sessions" : "Session");
  const commands = BINDINGS.commands.map((command) => ({ ...command, group: group(command.id) }));
  await fed(page, web, [SETUP, { ...BINDINGS, commands }, ...LIVE]);
  await page.keyboard.press("Control+b");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveAttribute("placeholder", "Search commands");
  const listed = () => page.locator("#keys-rows li").evaluateAll((all) => all.map((one) => one.querySelector(".name")?.textContent ?? `[${one.textContent}]`));
  const every = await listed();
  expect(every.filter((name) => name.startsWith("["))).toEqual(["[Monitor]", "[Sessions]", "[Session]"]);
  expect(every).toHaveLength(BINDINGS.commands.length + 3);
  await field(page).fill("sessions l");
  expect(await listed()).toEqual(["[Sessions]", "Open sessions list"]);
  await expect(page.locator("#keys-rows mark").first()).toBeVisible();
  await field(page).fill("zzz");
  expect(await listed()).toEqual([]);
  await expect(said(page)).toHaveText("No command matches");
  await expect(details(page)).toHaveText("");
  // With no command there is nothing to change.
  for (const key of ["Enter", "Delete"]) {
    await page.keyboard.press(key);
  }
  await button(page, "Reset").click();
  await expect(field(page)).toBeEnabled();
  await field(page).fill("x".repeat(4097));
  await expect(said(page)).toHaveText("Search is limited to 4096 bytes");
  // The search stays while another tab shows, and is gone when the screen opens anew.
  await field(page).fill("quit");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+b");
  await expect(field(page)).toHaveValue("");
  expect(await asked(page, "binding_remove")).toEqual([]);
  expect(await asked(page, "binding_reset")).toEqual([]);
});

test("WKEY-03: the keyboard and the mouse do all of it, one change at a time @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await opens(page);
  await expect(highlighted(page)).toHaveText("Command palette");
  await page.keyboard.press("ArrowDown");
  await expect(highlighted(page)).toHaveText("Direct keys mode");
  await page.keyboard.press("PageDown");
  await expect(page.locator('#keys-rows [aria-selected="true"]')).toBeInViewport();
  await page.locator('[id="binding-mode.prefixed"]').click();
  await expect(highlighted(page)).toHaveText("Prefixed keys mode");
  await expect(field(page)).toBeFocused();
  // Along the buttons, round either end, and back to the search with a character.
  await button(page, "Change").focus();
  for (const [key, name] of [
    ["ArrowLeft", "Reset all"],
    ["ArrowRight", "Change"],
    ["ArrowRight", "Remove"],
  ]) {
    await page.keyboard.press(key);
    await expect(button(page, name)).toBeFocused();
  }
  await page.keyboard.press("m");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("m");
  await field(page).fill("Next session");
  // Delete edits the search where there is something after the cursor.
  await page.keyboard.press("Home");
  await page.keyboard.press("Delete");
  await expect(field(page)).toHaveValue("ext session");
  expect(await asked(page, "binding_remove")).toEqual([]);
  await button(page, "Remove").focus();
  await page.keyboard.press("Space");
  const removed = await asked(page, "binding_remove");
  expect(removed).toMatchObject([{ command: "sessions.next", key: "Down" }]);
  // One that is not answered yet lets no other be asked.
  await button(page, "Reset").click();
  expect(await asked(page, "binding_reset")).toEqual([]);
  await tell(page, [{ type: "result", id: removed[0].id, error: null }]);
  await button(page, "Reset").click();
  expect(await asked(page, "binding_reset")).toMatchObject([{ command: "sessions.next" }]);
  const [reset] = await asked(page, "binding_reset");
  await tell(page, [{ type: "result", id: reset.id, error: null }]);

  // A click on another tab ends a capture, and so does a question that is closed by a click beside it.
  await button(page, "Change").click();
  await expect(field(page)).toBeDisabled();
  await expect(page.locator("#keys-rows")).toBeFocused();
  await page.locator("#scrim").click({ position: { x: 5, y: 5 } });
  await expect(page.locator("#list")).toBeHidden();
  await opens(page);
  await expect(said(page)).toHaveText("");
  await expect(field(page)).toBeEnabled();
  await button(page, "Reset all").click();
  await page.locator("#scrim").click({ position: { x: 5, y: 5 } });
  await expect(confirmation(page, "Reset all")).toBeHidden();
  await expect(field(page)).toBeVisible();
  // The palette takes the place of the screen, and of no question.
  await button(page, "Reset all").click();
  await page.keyboard.press("Control+p");
  await expect(confirmation(page, "Reset all")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+p");
  await expect(page.getByRole("combobox", { name: "Type a command" })).toBeVisible();
  expect(await asked(page, "binding_reset")).toHaveLength(1);
});

test("WKEY-03: a touch device shows the keys and changes none, with a keyboard of its own too", async ({ page, web }, info) => {
  await device(page);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await fed(page, web, LIVE);
  await expect(page.locator("#load-screen")).toBeHidden();
  await page.locator("#key-sessions").click();
  await page.getByRole("tab", { name: "Keys" }).click();
  await expect(field(page)).toBeVisible();
  await expect(page.locator("#keys-touch")).toBeVisible();
  for (const name of ["Change", "Remove", "Reset", "Reset all"]) {
    await expect(page.getByRole("button", { name, exact: true })).toBeHidden();
  }
  await finds(page, "Next session");
  const box = async (id: string) => (await page.locator(id).boundingBox()) as { y: number };
  expect((await box("#keys-search")).y).toBeGreaterThan((await box("#keys-rows")).y);
  for (const key of ["Enter", "Delete"]) {
    await page.keyboard.press(key);
    await expect(field(page)).toBeEnabled();
  }
  await expect(said(page)).toHaveText("");
  expect(await asked(page, "binding_remove")).toEqual([]);
  await field(page).fill("");
  await page.screenshot({ path: info.outputPath("phone.png") });
  // Over an on-screen keyboard the search is there with some of the commands.
  await onScreenKeyboard(page, KEYBOARD);
  await expect(field(page)).toBeInViewport({ ratio: 1 });
  await expect.poll(async () => (await box("#keys-search")).y).toBeLessThan(PHONE.height - KEYBOARD);
  await expect(page.locator('#keys-rows [aria-selected="true"]')).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: info.outputPath("phone-typing.png") });
});

test("what a lost connection did not answer is given up, and nothing is changed without one @all", async ({ page, web }) => {
  await fed(page, web, LIVE);
  await opens(page);
  await captures(page, "Next session", "q");
  await expect.poll(() => asked(page, "binding_set")).toMatchObject([{ command: "sessions.next", key: "Q", replace: false }]);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await expect(page.locator("#keys-rows")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeVisible();
});
