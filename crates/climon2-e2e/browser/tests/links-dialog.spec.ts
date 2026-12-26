// WLINK-03 and WLINK-04 at the Page layer (#1409), and WLINK-06 (#1958):
// the links dialog of a web view, as a table in the wide layout and as cards in the phone layout, its
// forms, and what it asks the web monitor for. Every expectation is written
// from those two rows, from resolution #1135 ("The links dialog" and
// "Pairing runs"), from links-dialog.md of the terminal monitor, whose forms
// and words these are ("From the palette" for WLINK-06), and from the web
// view protocol's pages of `relays`
// and the five relay requests.
//
// The test feeds the page what a web monitor would tell it and reads what
// the page sends, so that a pairing ends at a moment that the test knows.
// That a web monitor pairs with a real relay, refuses a second pairing,
// finishes one whose web view left and records each change is held at the
// Web layer (`tests/web_links_dialog.rs`).
import type { Locator, Page } from "@playwright/test";
import { PREFERENCES, asked, fed, relay, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";

const WIDE = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };
const LAYOUTS = [
  ["wide", WIDE],
  ["phone", PHONE],
] as const;

const [YAK, LAPTOP, OLD] = ["aa".repeat(32), "bb".repeat(32), "cc".repeat(32)];
const PIN = "12345678";
const BUSY = "a pairing is already under way";
const FORGOTTEN = "this relay is no longer remembered";

/** Three relays: one linked, one whose link is lost, and one that forgot this monitor. */
function relays(rows?: object[], notice = false): object {
  const lost = { down: true, state: "link_lost", label: "link lost", reason: "connection refused; check that the relay runs", commands: ["pair", "edit", "disconnect", "forget"] };
  const again = { down: true, state: "pair_again", label: "pair again", version: null, reason: "the relay forgot this monitor; pair again", commands: ["pair_again", "edit", "forget"] };
  return { type: "relays", rows: rows ?? [relay(YAK, "yak"), relay(LAPTOP, "laptop", lost), relay(OLD, "old", again)], notice };
}

const TOLD = [PREFERENCES, relays(), sessions([row("1", { order: 1 })]), { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false }];

/** Opens the dialog as the layout has it: by the links slot of the header, or by the strip's mark of the links. */
async function opens(page: Page, layout: string): Promise<void> {
  if (layout === "phone" && (await page.locator("#list").isVisible())) {
    // A phone opens on the sessions list.
    await page.keyboard.press("Escape");
  }
  await page.locator(layout === "wide" ? "#links" : "#strip-links").click();
  await expect(page.locator("#links-panel")).toBeVisible();
}

/** The relay commands whose buttons are to be seen, in their order. */
function commands(page: Page): Promise<string[]> {
  return page.locator("#links-more button:visible").allTextContents();
}

/** The key of the relay that is highlighted. */
function highlighted(page: Page): Promise<string | null> {
  return page.locator('#links-rows [aria-expanded="true"]').getAttribute("data-relay");
}

const card = (page: Page, key: string) => page.locator(`#links-rows [data-relay="${key}"]`);
const answer = (page: Page, id: unknown, rest: object = { error: null }) => tell(page, [{ type: "result", id, ...rest }]);

for (const [layout, size] of LAYOUTS) {
  test(`WLINK-04: the links dialog lists each relay with what applies to it, in the ${layout} layout @all`, async ({ page, web }, info) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    await opens(page, layout);
    await expect(page.locator("#links-title")).toHaveText("Monitor links");
    await expect(page.locator("#links-rows .relay")).toHaveCount(3);
    await expect(page.locator("#links-empty")).toBeHidden();
    // The first relay is highlighted, and says its fingerprint and when it was paired.
    expect(await highlighted(page)).toBe(YAK);
    await expect(page.locator("#links-print")).toHaveText("Fingerprint 1a2b-3c4d-5e6f-7a8b · paired 2026-11-27");
    await expect(page.locator("#links-reason")).toBeHidden();
    expect(await commands(page)).toEqual(["Edit", "Disconnect", "Forget"]);
    await expect(page.locator("#links-pair")).toHaveText("Pair");

    const cells = (key: string) =>
      card(page, key)
        .locator("> span")
        .evaluateAll((cells) => cells.map((cell) => ({ seen: cell.getClientRects().length > 0, ...cell.getBoundingClientRect().toJSON(), text: cell.textContent })));
    const yak = await cells(YAK);
    const laptop = await cells(LAPTOP);
    expect(yak.map(({ text }) => text)).toEqual(["yak", "linked", "0.4.1", "yak.lan:7222", "2026-12-24"]);
    if (layout === "wide") {
      // A table: its heads, and every cell of a relay on one line under them.
      await expect(page.locator("#links-heads")).toHaveText("NameStateVersionAddressLast linked");
      const heads = await page.locator("#links-heads span").evaluateAll((heads) => heads.map((head) => head.getBoundingClientRect().x));
      expect(yak.map(({ x }) => Math.round(x))).toEqual(heads.map(Math.round));
      expect(new Set(yak.map(({ y }) => y)).size).toBe(1);
      expect(laptop.every(({ seen }) => seen)).toBe(true);
      expect(yak.every(({ x }, at) => at === 0 || x > yak[at - 1].x)).toBe(true);
    } else {
      // Cards: a relay's name and its state, and the rest of the one that is expanded, each by its name.
      await expect(page.locator("#links-heads")).toBeHidden();
      expect(laptop.map(({ seen }) => seen)).toEqual([true, true, false, false, false]);
      expect(yak.every(({ seen }) => seen)).toBe(true);
      const labels = await card(page, YAK)
        .locator("> span")
        .evaluateAll((cells) => cells.slice(2).map((cell) => getComputedStyle(cell, "::before").content));
      expect(labels).toEqual(['"Version"', '"Address"', '"Last linked"']);
      // Pair is at the bottom edge of the sheet.
      const [pair, sheet] = await Promise.all([page.locator("#links-pair").boundingBox(), page.locator("#links-panel").boundingBox()]);
      expect(sheet && pair && sheet.y + sheet.height - (pair.y + pair.height)).toBeLessThan(24);
      expect(sheet && sheet.y + sheet.height).toBe(size.height);
    }
    await page.screenshot({ path: info.outputPath(`${layout}-links-dialog.png`) });

    // A press on another relay highlights it: why its link is down, and what applies to it.
    await card(page, LAPTOP).click();
    expect(await highlighted(page)).toBe(LAPTOP);
    await expect(page.locator("#links-reason")).toHaveText("connection refused; check that the relay runs");
    await page.keyboard.press("ArrowDown");
    expect(await highlighted(page)).toBe(OLD);
    expect(await commands(page)).toEqual(["Pair again", "Edit", "Forget"]);
    await page.keyboard.press("ArrowDown");
    expect(await highlighted(page)).toBe(OLD);
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    expect(await highlighted(page)).toBe(YAK);

    // What the web monitor says applies is what is offered.
    await tell(page, [relays([relay(YAK, "yak", { state: "link_disconnected", label: "disconnected", commands: ["pair", "edit", "reconnect", "forget"] })])]);
    expect(await commands(page)).toEqual(["Edit", "Reconnect", "Forget"]);
    await page.locator("#links-reconnect").click();
    expect(await asked(page, "relay_reconnect")).toEqual([{ type: "relay_reconnect", id: expect.any(Number), relay: YAK }]);
    const [{ id }] = await asked(page, "relay_reconnect");
    await answer(page, id, { error: { code: "unavailable", text: "pair with it again first" } });
    await expect(page.locator("#links-said")).toHaveText("pair with it again first");
    await tell(page, [relays()]);
    await page.keyboard.press("d");
    expect(await asked(page, "relay_disconnect")).toEqual([{ type: "relay_disconnect", id: expect.any(Number), relay: YAK }]);
    await expect(page.locator("#links-said")).toHaveText("");

    // Changes that are not followed are said, and no relay at all says what a relay is.
    await tell(page, [relays([], true)]);
    await expect(page.locator("#links-unfollowed")).toBeVisible();
    await expect(page.locator("#links-empty")).toContainText("A relay is a program on another machine");
    await expect(page.locator("#links-more")).toBeHidden();
    await expect(page.locator("#links-pair")).toBeVisible();

    // A tap outside the list closes the dialog.
    await page.mouse.click(size.width / 2, 4);
    await expect(page.locator("#links-panel")).toBeHidden();
  });

  test(`WLINK-04: a relay is edited and forgotten, and an edit of a relay that is forgotten elsewhere is told, in the ${layout} layout`, async ({ page, web }, info) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    await opens(page, layout);
    await card(page, LAPTOP).click();
    await page.locator("#links-edit").click();
    await expect(page.locator("#links-title")).toHaveText("Edit the relay");
    await expect(page.locator("#links-list")).toBeHidden();
    await expect(page.locator("#links-name")).toBeFocused();
    await expect(page.locator("#links-name")).toHaveValue("laptop");
    await expect(page.locator("#links-address")).toHaveValue("laptop.lan:7222");
    await expect(page.locator("#links-pin-row")).toBeHidden();
    await expect(page.locator("#links-form button:visible")).toHaveText(["Cancel", "Save"]);
    await page.screenshot({ path: info.outputPath(`${layout}-links-edit.png`) });
    // A tap outside does nothing over a form.
    await page.mouse.click(size.width / 2, 4);
    await expect(page.locator("#links-form")).toBeVisible();
    // Only what changed is asked for.
    await page.locator("#links-name").fill("ox");
    await page.keyboard.press("Enter");
    const edits = await asked(page, "relay_edit");
    expect(edits).toEqual([{ type: "relay_edit", id: expect.any(Number), relay: LAPTOP, name: "ox", address: null }]);
    await expect(page.locator("#links-form")).toBeVisible();
    await answer(page, edits[0].id, { error: { code: "invalid", text: "a relay is called ox already" } });
    await expect(page.locator("#links-error")).toHaveText("a relay is called ox already");
    await expect(page.locator("#links-name")).toHaveValue("ox");
    await page.locator("#links-address").fill("10.0.0.3:7222");
    await page.locator("#links-submit").click();
    const [, second] = await asked(page, "relay_edit");
    expect(second).toEqual({ type: "relay_edit", id: expect.any(Number), relay: LAPTOP, name: "ox", address: "10.0.0.3:7222" });
    await answer(page, second.id);
    await expect(page.locator("#links-form")).toBeHidden();
    await expect(page.locator("#links-list")).toBeVisible();

    // Escape closes a form, and not the dialog.
    await page.keyboard.press("e");
    await expect(page.locator("#links-form")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator("#links-form")).toBeHidden();
    await expect(page.locator("#links-panel")).toBeVisible();

    // The relay is forgotten from another web view while this one edits it.
    await page.locator("#links-edit").click();
    await page.locator("#links-name").fill("mine");
    await tell(page, [relays([relay(YAK, "yak"), relay(OLD, "old")])]);
    await expect(page.locator("#links-form")).toBeHidden();
    await expect(page.locator("#links-said")).toHaveText(FORGOTTEN);
    await expect(page.locator("#links-rows .relay")).toHaveCount(2);
    expect(await asked(page, "relay_edit")).toHaveLength(2);

    // A Forget asks first, with Cancel focused, and a tap outside cancels it.
    await tell(page, [relays()]);
    expect(await highlighted(page)).toBe(YAK);
    await page.locator("#links-forget").click();
    await expect(page.locator("#forget-panel")).toBeVisible();
    await expect(page.locator("#forget-asks")).toContainText("Forget yak?");
    await expect(page.locator("#forget-asks")).toContainText("linking with it again needs a new PIN");
    await expect(page.locator("#forget-cancel")).toBeFocused();
    await page.screenshot({ path: info.outputPath(`${layout}-links-forget.png`) });
    await page.mouse.click(size.width / 2, 4);
    await expect(page.locator("#forget-panel")).toBeHidden();
    await expect(page.locator("#links-panel")).toBeVisible();
    expect(await asked(page, "relay_forget")).toEqual([]);
    await page.keyboard.press("Delete");
    await expect(page.locator("#forget-cancel")).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(page.locator("#forget-confirm")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("#forget-panel")).toBeHidden();
    expect(await asked(page, "relay_forget")).toEqual([{ type: "relay_forget", id: expect.any(Number), relay: YAK }]);
    await tell(page, [relays([relay(OLD, "old")])]);
    await expect(page.locator("#links-rows .relay")).toHaveCount(1);
    await expect(page.locator("#links-said")).toHaveText("");
    await expect(page.locator("#links-panel")).toBeVisible();
  });

  test(`WLINK-03: a pairing is asked for once, its PIN is never shown or kept, and a refused one keeps its form, in the ${layout} layout @all`, async ({ page, web }, info) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    await opens(page, layout);
    await page.locator("#links-pair").click();
    await expect(page.locator("#links-title")).toHaveText("Pair with a relay");
    await expect(page.locator("#links-address")).toBeFocused();
    await expect(page.locator("#links-name-row")).toBeHidden();
    await expect(page.locator("#links-address")).toHaveAttribute("placeholder", "host:port");
    const pin = page.locator("#links-pin");
    await expect(pin).toHaveAttribute("placeholder", "8 digits");
    // A numeric keypad, nothing that a browser fills in or keeps, and a mark for each digit.
    await expect(pin).toHaveAttribute("inputmode", "numeric");
    await expect(pin).toHaveAttribute("autocomplete", "off");
    const masked = await pin.evaluate((pin: HTMLInputElement) => pin.type === "password" || getComputedStyle(pin).getPropertyValue("-webkit-text-security") === "disc");
    expect(masked).toBe(true);
    expect(await pin.evaluate((pin) => pin.closest("form"))).toBeNull();
    // Nothing shows the digits: the form has its two buttons and no other control.
    await expect(page.locator("#links-form").locator("button:visible, input:visible, a:visible, [role=button]:visible, [role=switch]:visible, [role=checkbox]:visible")).toHaveCount(4);
    await expect(page.locator("#links-form button:visible")).toHaveText(["Cancel", "Pair"]);
    await expect(page.locator("#links-pin-note")).toContainText("A provider of the connection between this browser and the web monitor could see it.");

    // What cannot be a pairing is not asked for.
    await page.locator("#links-submit").click();
    await expect(page.locator("#links-error")).toHaveText("type the address that reaches the relay");
    await page.locator("#links-address").fill("buildbox.lan:7222");
    await pin.fill("1234");
    await page.keyboard.press("Enter");
    await expect(page.locator("#links-error")).toHaveText("a PIN is 8 digits; hyphens and spaces are ignored");
    expect(await asked(page, "relay_pair")).toEqual([]);

    await pin.fill("1234-5678");
    await page.screenshot({ path: info.outputPath(`${layout}-links-pair.png`) });
    await page.keyboard.press("Enter");
    const [first] = await asked(page, "relay_pair");
    expect(first).toEqual({ type: "relay_pair", id: expect.any(Number), relay: null, address: "buildbox.lan:7222", pin: PIN });
    await expect(page.locator("#links-form-says")).toHaveText("Pairing with the relay at buildbox.lan:7222...");
    await expect(page.locator("#links-submit")).toBeDisabled();
    // The PIN is in its field and nowhere else of the browser.
    const kept = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.cookie, location.href, history.state]));
    expect(kept).not.toContain(PIN);
    expect(kept).not.toContain("1234-5678");
    expect(await page.evaluate(() => document.body.innerText + document.body.innerHTML)).not.toContain(PIN);

    // Another pairing runs: this one is refused, and its form stays filled.
    await answer(page, first.id, { error: { code: "busy", text: BUSY } });
    await expect(page.locator("#links-error")).toHaveText(BUSY);
    await expect(page.locator("#links-address")).toHaveValue("buildbox.lan:7222");
    await expect(pin).toHaveValue("1234-5678");
    await expect(page.locator("#links-submit")).toBeEnabled();

    // It is submitted again and pairs: the new relay is named next, and the PIN is gone.
    await page.locator("#links-submit").click();
    const [, second] = await asked(page, "relay_pair");
    expect(second).toEqual({ ...first, id: second.id });
    const [NEW, print] = ["dd".repeat(32), "9a8b-7c6d-5e4f-3a2b"];
    const named = { fingerprint: print, paired: "2026-12-25" };
    await tell(page, [relays([relay(YAK, "yak"), relay(NEW, "buildbox", named)])]);
    await answer(page, second.id, { error: null, relay: NEW, name: "buildbox", suggested: "buildbox", fingerprint: print, known: false });
    await expect(page.locator("#links-title")).toHaveText("Name the relay");
    await expect(page.locator("#links-form-says")).toHaveText(`Paired. Suggested name: buildbox. Its key fingerprint is ${print}: compare it with the relay's screen.`);
    await expect(pin).toBeHidden();
    await expect(pin).toHaveValue("");
    await expect(page.locator("#links-name")).toHaveValue("buildbox");
    await expect(page.locator("#links-name")).toBeFocused();
    await expect(page.locator("#links-form button:visible")).toHaveText(["Cancel", "Keep name"]);
    await page.screenshot({ path: info.outputPath(`${layout}-links-naming.png`) });
    await page.locator("#links-name").fill("box");
    await page.locator("#links-submit").click();
    const [rename] = await asked(page, "relay_edit");
    expect(rename).toEqual({ type: "relay_edit", id: expect.any(Number), relay: NEW, name: "box", address: null });
    await answer(page, rename.id);
    await expect(page.locator("#links-form")).toBeHidden();
    expect(await highlighted(page)).toBe(NEW);

    // A relay that forgot this monitor is paired with again, by its PIN alone.
    await tell(page, [relays()]);
    await card(page, OLD).click();
    await page.locator("#links-pair-again").click();
    await expect(page.locator("#links-address-row")).toBeHidden();
    await expect(page.locator("#links-form-says")).toHaveText("Pair again with the relay at old.lan:7222.");
    await expect(pin).toBeFocused();
    await expect(pin).toHaveValue("");
    await pin.fill("8765 4321");
    await page.keyboard.press("Enter");
    const [, , third] = await asked(page, "relay_pair");
    expect(third).toEqual({ type: "relay_pair", id: expect.any(Number), relay: OLD, address: null, pin: "87654321" });
    await answer(page, third.id, { error: null, relay: OLD, name: "old", suggested: "oldbox", fingerprint: print, known: true });
    await expect(page.locator("#links-form")).toBeHidden();
    await expect(page.locator("#links-said")).toHaveText(`paired with old (key fingerprint ${print})`);
    await expect(pin).toHaveValue("");
  });
}

test("WLINK-03: the PIN is cleared when the connection is lost, and nothing can be asked for then", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await fed(page, web, TOLD);
  await opens(page, "wide");
  await page.keyboard.press("p");
  await page.locator("#links-address").fill("buildbox.lan:7222");
  await page.locator("#links-pin").fill(PIN);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await expect(page.locator("#links-pin")).toHaveValue("");
  await expect(page.locator("#links-address")).toHaveValue("buildbox.lan:7222");
  await expect(page.locator("#links-submit")).toBeDisabled();
  expect(await asked(page, "relay_pair")).toEqual([]);
  // No PIN can be typed while it is lost.
  await expect(page.locator("#links-pin")).toBeDisabled();
});

test("WLINK-03: a pairing that runs as the connection is lost says that the list will tell", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await fed(page, web, TOLD);
  await opens(page, "wide");
  await page.locator("#links-pair").click();
  await page.locator("#links-address").fill("buildbox.lan:7222");
  await page.locator("#links-pin").fill(PIN);
  await page.keyboard.press("Enter");
  expect(await asked(page, "relay_pair")).toHaveLength(1);
  await page.evaluate(() => ends());
  await expect(page.locator("#links-error")).toHaveText("The connection was lost. If the pairing succeeds, the relay appears in the list.");
  await expect(page.locator("#links-pin")).toHaveValue("");
});

for (const [layout, size] of LAYOUTS) {
  test(`WLINK-03: a tap on a link toast opens the dialog on its relay, in the ${layout} layout`, async ({ page, web }) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    if (layout === "phone") {
      await page.keyboard.press("Escape");
    }
    const toast = { id: 1, kind: "link", state: "link_lost", session: null, machine: "laptop", text: "Link lost", detail: null, remaining_ms: 3000 };
    await tell(page, [{ type: "toast", toast }]);
    await page.locator("#toast-go").click();
    await expect(page.locator("#links-panel")).toBeVisible();
    expect(await highlighted(page)).toBe(LAPTOP);
    await expect(page.locator("#links-reason")).toHaveText("connection refused; check that the relay runs");
    // Over another panel, the dialog takes its place.
    await page.keyboard.press("Escape");
    await expect(page.locator("#links-panel")).toBeHidden();
    const [way, panel] = layout === "wide" ? ["#settings", "#settings-panel"] : ["#strip-sessions", "#list"];
    await page.locator(way).click();
    await expect(page.locator(panel)).toBeVisible();
    await tell(page, [{ type: "toast", toast: { ...toast, id: 2, machine: "old", state: "pair_again", text: "Pair again" } }]);
    await page.locator("#toast-go").click();
    await expect(page.locator(panel)).toBeHidden();
    await expect(page.locator("#links-panel")).toBeVisible();
    expect(await highlighted(page)).toBe(OLD);
  });
}

test("WLINK-04: Left and Right go along the buttons under the relays, as in a terminal monitor @all", async ({ page, web }) => {
  await fed(page, web, TOLD);
  await opens(page, "wide");
  await page.locator("#links-edit").focus();
  for (const [key, to] of [
    ["ArrowRight", "disconnect"],
    ["ArrowRight", "forget"],
    ["ArrowRight", "pair"],
    ["ArrowRight", "edit"],
    ["ArrowLeft", "pair"],
    ["ArrowLeft", "forget"],
  ]) {
    await page.keyboard.press(key);
    await expect(page.locator(`#links-${to}`), key).toBeFocused();
  }
  // With another key held it is none of the dialog's, and on a relay it goes nowhere.
  await page.keyboard.press("Shift+ArrowLeft");
  await expect(page.locator("#links-forget")).toBeFocused();
  await card(page, YAK).focus();
  await page.keyboard.press("ArrowRight");
  await expect(card(page, YAK)).toBeFocused();
});

test("WLINK-04: Monitor links opens the dialog by its key and from the palette, and the relay commands run by their keys in it alone", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await fed(page, web, TOLD);
  await page.keyboard.press("Control+l");
  await expect(page.locator("#links-panel")).toBeVisible();
  await expect(page.locator("#links-pair")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.locator("#links-panel")).toBeHidden();
  // The keys of the dialog are the session's while it is closed.
  await page.keyboard.press("p");
  await expect(page.locator("#links-panel")).toBeHidden();
  await page.locator("#commands").click();
  await page.locator("#palette-search").fill("Monitor links");
  await page.keyboard.press("Enter");
  await expect(page.locator("#links-panel")).toBeVisible();
  await page.keyboard.press("p");
  await expect(page.locator("#links-title")).toHaveText("Pair with a relay");
  // A letter typed into a field of a form is no command.
  await page.keyboard.type("ed.lan:7222");
  await expect(page.locator("#links-address")).toHaveValue("ed.lan:7222");
  await page.locator("#links-cancel").click();
  await expect(page.locator("#links-list")).toBeVisible();
  expect(await asked(page, "relay_pair")).toEqual([]);
});

/** The requests that do something to a relay. */
const REQUESTS = ["relay_pair", "relay_edit", "relay_disconnect", "relay_reconnect", "relay_forget"];

/** Every request about a relay that the page sent, by its type. */
async function sent(page: Page): Promise<string[]> {
  const each = await Promise.all(REQUESTS.map(async (type) => (await asked(page, type)).map(() => type)));
  return each.flat();
}

/** Opens the palette by its key, finds the command `name` and chooses it with Enter, which opens the dialog. */
async function chooses(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+p");
  await page.locator("#palette-search").fill(name);
  await expect(page.locator('#palette-rows [aria-selected="true"] .name')).toHaveText(name);
  await page.keyboard.press("Enter");
  await expect(page.locator("#palette-search")).toBeHidden();
  await expect(page.locator("#links-panel")).toBeVisible();
}

/** Closes the dialog with Escape. */
async function closes(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await expect(page.locator("#links-panel")).toBeHidden();
}

for (const [layout, size] of LAYOUTS) {
  test(`WLINK-06: a relay command chosen in the palette opens the dialog and does nothing to a relay, in the ${layout} layout @all`, async ({ page, web }) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    // With the dialog closed each is listed with its key there, and none as one that cannot run.
    await page.keyboard.press("Control+p");
    await page.locator("#palette-search").fill(" relay");
    const listed = await page.locator("#palette-rows li").evaluateAll((items) => items.map((item) => [item.children[0].textContent, item.children[1].textContent, item.getAttribute("aria-disabled")]));
    expect(listed).toEqual([
      ["Pair relay", "P in the dialog", "false"],
      ["Edit relay", "E in the dialog", "false"],
      ["Disconnect relay", "D in the dialog", "false"],
      ["Reconnect relay", "R in the dialog", "false"],
      ["Forget relay", "Delete in the dialog", "false"],
    ]);
    await page.keyboard.press("Escape");

    // Forget: the keyboard is on its button, and stays there as another relay is chosen.
    await chooses(page, "Forget relay");
    await expect(page.locator("#links-title")).toHaveText("Monitor links");
    expect(await highlighted(page)).toBe(YAK);
    await expect(page.locator("#links-forget")).toBeFocused();
    await expect(page.locator("#forget-panel")).toBeHidden();
    await page.keyboard.press("ArrowDown");
    expect(await highlighted(page)).toBe(LAPTOP);
    await expect(page.locator("#links-forget")).toBeFocused();
    // Pressed there, it asks first, with Cancel focused.
    await page.keyboard.press("Enter");
    await expect(page.locator("#forget-panel")).toBeVisible();
    await expect(page.locator("#forget-name")).toHaveText("laptop");
    await expect(page.locator("#forget-cancel")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("#forget-panel")).toBeHidden();
    expect(await sent(page)).toEqual([]);
    await closes(page);

    // Disconnect: the dialog highlights the relay that it did, and nothing is asked for until the button is pressed.
    await chooses(page, "Disconnect relay");
    expect(await highlighted(page)).toBe(LAPTOP);
    await expect(page.locator("#links-disconnect")).toBeFocused();
    expect(await sent(page)).toEqual([]);
    await page.keyboard.press("Space");
    expect(await asked(page, "relay_disconnect")).toMatchObject([{ relay: LAPTOP }]);
    // The button goes with the link, and the keyboard is on Close.
    const disconnected = { down: true, state: "disconnected", label: "disconnected", reason: null, commands: ["pair", "edit", "reconnect", "forget"] };
    await tell(page, [relays([relay(YAK, "yak"), relay(LAPTOP, "laptop", disconnected)])]);
    await expect(page.locator("#links-disconnect")).toBeHidden();
    await expect(page.locator("#close-links")).toBeFocused();
    await closes(page);

    // Reconnect: on its button, and on Close once a relay is chosen that has none.
    await chooses(page, "Reconnect relay");
    await expect(page.locator("#links-reconnect")).toBeFocused();
    await page.keyboard.press("ArrowUp");
    expect(await highlighted(page)).toBe(YAK);
    await expect(page.locator("#close-links")).toBeFocused();
    await closes(page);
    // On Close at once where the highlighted relay has none.
    await chooses(page, "Reconnect relay");
    await expect(page.locator("#close-links")).toBeFocused();
    await closes(page);

    // Edit: on its button, with no form open.
    await chooses(page, "Edit relay");
    await expect(page.locator("#links-edit")).toBeFocused();
    await expect(page.locator("#links-form")).toBeHidden();
    await closes(page);

    // Pair: the form for a new relay, whichever is highlighted.
    await tell(page, [relays()]);
    await page.keyboard.press("Control+l");
    await card(page, OLD).click();
    await closes(page);
    await chooses(page, "Pair relay");
    await expect(page.locator("#links-title")).toHaveText("Pair with a relay");
    await expect(page.locator("#links-address")).toBeFocused();
    await expect(page.locator("#links-address")).toHaveValue("");
    await page.keyboard.press("Escape");
    await expect(page.locator("#links-list")).toBeVisible();
    expect(await highlighted(page)).toBe(OLD);
    await closes(page);
    expect(await sent(page)).toEqual(["relay_disconnect"]);

    // With no relay remembered a command opens the dialog with the keyboard on Close.
    await tell(page, [relays([])]);
    await chooses(page, "Edit relay");
    await expect(page.locator("#links-empty")).toBeVisible();
    await expect(page.locator("#close-links")).toBeFocused();
    await closes(page);

    // Once the connection is lost nothing can be asked for: no form opens, and the keyboard is on Close.
    await page.evaluate(() => ends());
    await expect(page.locator("#lost")).toBeVisible();
    await chooses(page, "Pair relay");
    await expect(page.locator("#links-form")).toBeHidden();
    await expect(page.locator("#close-links")).toBeFocused();
    expect(await sent(page)).toEqual(["relay_disconnect"]);
  });
}

for (const [layout, size] of LAYOUTS) {
  test(`WLINK-04: a click in the links dialog counts, though news about a relay comes while the button is down, in the ${layout} layout @all`, async ({ page, web, clocks }) => {
    await page.setViewportSize(size);
    await fed(page, web, TOLD);
    // The load screen lies over the page until it has faded.
    await expect(page.locator("#load-screen")).toBeHidden();
    await opens(page, layout);
    const seen = () => page.locator("#links-rows .relay .name").allTextContents();
    /** Presses `what`, has `news` come, and lets go: what was there stood still until then. */
    const presses = async (what: Locator, news: object) => {
      const [at, names] = [await what.boundingBox(), await seen()];
      await what.hover();
      await page.mouse.down();
      await tell(page, [news]);
      const now = [await what.boundingBox(), await seen()];
      await page.mouse.up();
      return { before: [at, names], now };
    };
    const down = { down: true, state: "link_disconnected", label: "disconnected", reason: "disconnected here", commands: ["pair", "edit", "reconnect", "forget"] };

    // Another relay's link goes down, and the relays come in another order.
    const row = await presses(card(page, LAPTOP), relays([relay(OLD, "old"), relay(LAPTOP, "laptop"), relay(YAK, "yak", down)]));
    expect(await highlighted(page)).toBe(LAPTOP);
    expect(row.now).toEqual(row.before);
    expect(await seen()).toEqual(["old", "laptop", "yak"]);

    // The highlighted relay's own link goes down, which has it say why and changes its buttons.
    const button = await presses(page.locator("#links-forget"), relays([relay(LAPTOP, "laptop", down), relay(YAK, "yak")]));
    await expect(page.locator("#forget-panel")).toBeVisible();
    expect(button.now).toEqual(button.before);
    await page.locator("#forget-cancel").click();
    expect(await seen()).toEqual(["laptop", "yak"]);
    expect(await commands(page)).toEqual(["Edit", "Reconnect", "Forget"]);
    await expect(page.locator("#links-reason")).toHaveText("disconnected here");

    // News leaves the keyboard where it is: on the row, and on a button.
    for (const what of [card(page, LAPTOP), page.locator("#links-edit")]) {
      await what.focus();
      const element = await what.elementHandle();
      await tell(page, [relays([relay(YAK, "yak"), relay(LAPTOP, "laptop")])]);
      await tell(page, [relays([relay(LAPTOP, "laptop", down), relay(YAK, "yak")])]);
      await expect(what).toBeFocused();
      expect(await what.evaluate((now, before) => now === before, element)).toBe(true);
    }

    // Let go elsewhere, it does nothing, and the news shows a moment later.
    await card(page, YAK).hover();
    await page.mouse.down();
    await tell(page, [relays([relay(YAK, "yak"), relay(LAPTOP, "laptop")])]);
    await page.locator("#links-title").hover();
    await page.mouse.up();
    await clocks.advance(1_000);
    expect(await seen()).toEqual(["yak", "laptop"]);
    expect(await highlighted(page)).toBe(LAPTOP);

    // The highlighted relay goes, and the highlight with it to another one, to which the button does nothing.
    await presses(page.locator("#links-disconnect"), relays([relay(YAK, "yak")]));
    expect(await seen()).toEqual(["yak"]);
    expect(await highlighted(page)).toBe(YAK);
    expect(await asked(page, "relay_disconnect")).toEqual([]);
    // Pressed now, it is for that one.
    await page.locator("#links-disconnect").click();
    expect(await asked(page, "relay_disconnect")).toEqual([{ type: "relay_disconnect", id: expect.any(Number), relay: YAK }]);

    // The connection is lost under a press: nothing is asked for, and no form opens.
    await page.locator("#links-edit").hover();
    await page.mouse.down();
    await page.evaluate(() => ends());
    await expect(page.locator("#lost")).toBeVisible();
    await page.mouse.up();
    await expect(page.locator("#links-edit")).toBeDisabled();
    await expect(page.locator("#links-form")).toBeHidden();
  });
}
